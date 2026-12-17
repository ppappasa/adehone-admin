//! Download statistics and ranking for the skill catalog (`docs/skill-registry-design.md` 6,
//! ADR-0020).

use std::collections::HashMap;

use sqlx::{Sqlite, SqlitePool, Transaction};
use synapse_lab_domain::format_unix_utc;

use crate::dto::SkillStatsDto;
use crate::error::ApiError;

/// "Recent" means the last 30 UTC dates including today.
const RECENT_DAYS: i64 = 30;

/// UTC date (`YYYY-MM-DD`) of a Unix time.
pub(crate) fn utc_day(unix: i64) -> String {
    format_unix_utc(unix)[..10].to_owned()
}

/// Counts one delivery of an archive. The skill owner's own downloads are not counted, so test
/// installs do not inflate the figures. Runs in the transaction that writes the audit record.
pub(crate) async fn record_download_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    skill_id: &str,
    version_id: &str,
    user_id: &str,
    owner_id: &str,
) -> Result<(), ApiError> {
    if user_id == owner_id {
        return Ok(());
    }
    sqlx::query(
        r#"INSERT INTO skill_downloads (skill_id, version_id, user_id, day, count)
           VALUES (?, ?, ?, ?, 1)
           ON CONFLICT (skill_id, version_id, user_id, day) DO UPDATE SET count = count + 1"#,
    )
    .bind(skill_id)
    .bind(version_id)
    .bind(user_id)
    .bind(utc_day(now_unix))
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("record download count"))?;
    Ok(())
}

/// Statistics of every live skill. `popularityRank` goes to skills with an approved version only:
/// recent installers, then all installers (both descending), then oldest first, then id. There
/// are no shared ranks. The catalog is small, so this is computed per request.
pub(crate) async fn load_stats(
    db: &SqlitePool,
    now_unix: i64,
) -> Result<HashMap<String, SkillStatsDto>, ApiError> {
    let since = utc_day(now_unix - (RECENT_DAYS - 1) * 86_400);
    let rows = sqlx::query_as::<_, (String, String, i64, i64, i64, i64)>(
        r#"SELECT s.id, s.created_at,
                  COALESCE((SELECT SUM(d.count) FROM skill_downloads d WHERE d.skill_id = s.id), 0),
                  (SELECT COUNT(DISTINCT d.user_id) FROM skill_downloads d WHERE d.skill_id = s.id),
                  (SELECT COUNT(DISTINCT d.user_id) FROM skill_downloads d
                   WHERE d.skill_id = s.id AND d.day >= ?1),
                  EXISTS (SELECT 1 FROM skill_versions v
                          WHERE v.skill_id = s.id AND v.status IN ('ACTIVE', 'BLOCKED'))
           FROM skills s
           WHERE s.deleted_at IS NULL AND s.status = 'ACTIVE'"#,
    )
    .bind(&since)
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("skill statistics"))?;

    let mut ranked: Vec<&(String, String, i64, i64, i64, i64)> =
        rows.iter().filter(|r| r.5 != 0).collect();
    ranked.sort_by(|a, b| {
        b.4.cmp(&a.4)
            .then(b.3.cmp(&a.3))
            .then(a.1.cmp(&b.1))
            .then(a.0.cmp(&b.0))
    });
    let rank_of: HashMap<&str, u32> = ranked
        .iter()
        .enumerate()
        .map(|(i, r)| (r.0.as_str(), i as u32 + 1))
        .collect();

    Ok(rows
        .iter()
        .map(|(id, _, downloads, installers, recent, _)| {
            (
                id.clone(),
                SkillStatsDto {
                    download_count: (*downloads).max(0) as u64,
                    installer_count: (*installers).max(0) as u64,
                    recent_installer_count: (*recent).max(0) as u64,
                    popularity_rank: rank_of.get(id.as_str()).copied(),
                },
            )
        })
        .collect())
}

pub(crate) fn empty_stats() -> SkillStatsDto {
    SkillStatsDto {
        download_count: 0,
        installer_count: 0,
        recent_installer_count: 0,
        popularity_rank: None,
    }
}

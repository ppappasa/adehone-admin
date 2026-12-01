use std::io::Read;

use flate2::read::GzDecoder;
use zeroize::Zeroizing;

use crate::error::SkillPackageError;
use crate::limits::{MAX_COMPRESSED_BYTES, MAX_EXPANDED_TAR_BYTES};

const BLOCK_SIZE: usize = 512;

/// Parsed regular file entry from an in-memory ustar archive.
#[derive(Debug, Clone)]
pub struct TarFileEntry {
    pub path: String,
    pub executable: bool,
    /// Plaintext file bytes, wiped on drop.
    pub data: Zeroizing<Vec<u8>>,
}

/// Decompresses a gzip stream in memory with strict compressed and expanded limits,
/// then parses strict POSIX ustar regular-file entries.
pub fn parse_gzip_ustar(compressed: &[u8]) -> Result<Vec<TarFileEntry>, SkillPackageError> {
    if compressed.len() > MAX_COMPRESSED_BYTES {
        return Err(SkillPackageError::CompressedTooLarge {
            max_bytes: MAX_COMPRESSED_BYTES,
            actual_bytes: compressed.len(),
        });
    }

    let tar_bytes = Zeroizing::new(decompress_gzip_bounded(compressed, MAX_EXPANDED_TAR_BYTES)?);
    parse_ustar_bytes(&tar_bytes)
}

fn decompress_gzip_bounded(
    compressed: &[u8],
    max_expanded: usize,
) -> Result<Vec<u8>, SkillPackageError> {
    let mut decoder = GzDecoder::new(compressed);
    let mut limited = (&mut decoder).take((max_expanded as u64) + 1);
    let mut out = Vec::new();
    limited
        .read_to_end(&mut out)
        .map_err(|e| SkillPackageError::GzipInvalid(e.to_string()))?;

    if out.len() > max_expanded {
        return Err(SkillPackageError::ExpandedTooLarge {
            max_bytes: max_expanded,
        });
    }
    Ok(out)
}

fn parse_ustar_bytes(tar: &[u8]) -> Result<Vec<TarFileEntry>, SkillPackageError> {
    if tar.is_empty() || tar.len() % BLOCK_SIZE != 0 {
        return Err(SkillPackageError::TarInvalid(
            "tar stream is empty or not aligned to 512-byte blocks".into(),
        ));
    }

    let mut entries = Vec::new();
    let mut offset = 0usize;
    let mut saw_end_of_archive = false;

    while offset < tar.len() {
        let header = &tar[offset..offset + BLOCK_SIZE];

        if is_zero_block(header) {
            // Require at least two zero blocks for end-of-archive and reject any trailing non-zero data.
            if offset + BLOCK_SIZE >= tar.len() {
                return Err(SkillPackageError::TarInvalid(
                    "missing second zero block at end of archive".into(),
                ));
            }
            if !tar[offset..].iter().all(|&b| b == 0) {
                return Err(SkillPackageError::TrailingTarData);
            }
            saw_end_of_archive = true;
            break;
        }

        let entry_index = entries.len();
        verify_ustar_magic(header)?;
        verify_checksum(header, entry_index)?;

        let path = extract_ustar_path(header)?;
        let typeflag = header[156];
        if typeflag != b'0' && typeflag != b'\0' {
            return Err(SkillPackageError::NonRegularEntry { path, typeflag });
        }

        let mode = parse_octal(&header[100..108])?;
        let size_u64 = parse_octal(&header[124..136])?;
        let size = usize::try_from(size_u64)
            .map_err(|_| SkillPackageError::TarInvalid("entry size overflow".into()))?;

        let data_start = offset + BLOCK_SIZE;
        let data_end = data_start
            .checked_add(size)
            .ok_or_else(|| SkillPackageError::TarInvalid("entry offset overflow".into()))?;
        let padded_size = size.div_ceil(BLOCK_SIZE) * BLOCK_SIZE;
        let next_offset = data_start
            .checked_add(padded_size)
            .ok_or_else(|| SkillPackageError::TarInvalid("padded offset overflow".into()))?;

        if next_offset > tar.len() {
            return Err(SkillPackageError::TarInvalid(format!(
                "truncated data for entry '{path}'"
            )));
        }

        entries.push(TarFileEntry {
            path,
            executable: (mode & 0o111) != 0,
            data: Zeroizing::new(tar[data_start..data_end].to_vec()),
        });

        offset = next_offset;
    }

    if !saw_end_of_archive {
        return Err(SkillPackageError::TarInvalid(
            "archive missing end-of-archive zero blocks".into(),
        ));
    }

    Ok(entries)
}

fn is_zero_block(block: &[u8]) -> bool {
    block.iter().all(|&b| b == 0)
}

fn verify_ustar_magic(header: &[u8]) -> Result<(), SkillPackageError> {
    let magic = &header[257..263];
    let version = &header[263..265];
    if magic != b"ustar\0" || version != b"00" {
        return Err(SkillPackageError::TarInvalid(
            "header is not POSIX ustar (magic='ustar\\0', version='00')".into(),
        ));
    }
    Ok(())
}

fn verify_checksum(header: &[u8], entry_index: usize) -> Result<(), SkillPackageError> {
    let stored = parse_octal(&header[148..156])?;
    let mut computed: u64 = 0;
    for (idx, &byte) in header.iter().enumerate() {
        if (148..156).contains(&idx) {
            computed += u64::from(b' ');
        } else {
            computed += u64::from(byte);
        }
    }
    if computed != stored {
        return Err(SkillPackageError::TarChecksumMismatch { index: entry_index });
    }
    Ok(())
}

fn extract_ustar_path(header: &[u8]) -> Result<String, SkillPackageError> {
    let name = read_nul_terminated_utf8(&header[0..100])?;
    let prefix = read_nul_terminated_utf8(&header[345..500])?;
    if prefix.is_empty() {
        Ok(name)
    } else {
        Ok(format!("{prefix}/{name}"))
    }
}

fn read_nul_terminated_utf8(slice: &[u8]) -> Result<String, SkillPackageError> {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    let s = std::str::from_utf8(&slice[..end])
        .map_err(|_| SkillPackageError::TarInvalid("non-UTF-8 path in tar header".into()))?;
    Ok(s.to_owned())
}

fn parse_octal(field: &[u8]) -> Result<u64, SkillPackageError> {
    let trimmed: Vec<u8> = field
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .filter(|&b| b != b' ')
        .collect();

    if trimmed.is_empty() {
        return Ok(0);
    }

    let s = std::str::from_utf8(&trimmed)
        .map_err(|_| SkillPackageError::TarInvalid("non-ASCII octal field".into()))?;
    u64::from_str_radix(s, 8)
        .map_err(|_| SkillPackageError::TarInvalid(format!("invalid octal field '{s}'")))
}

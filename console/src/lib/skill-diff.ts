import type { AdminSkillVersionDto } from "./api-client";

export type FileChange = "added" | "changed" | "same";

export interface RemovedFile {
  skillName: string;
  path: string;
}

export interface VersionDiff {
  /** The newest version still being distributed; blocked versions are never a baseline. */
  baseline: AdminSkillVersionDto | undefined;
  changeOf: (skillName: string, path: string) => FileChange;
  removed: RemovedFile[];
  counts: { added: number; changed: number; removed: number };
}

function filesOf(version: AdminSkillVersionDto) {
  return version.skills.flatMap((skill) =>
    skill.files.map((file) => ({ skillName: skill.name, file }))
  );
}

const keyOf = (skillName: string, path: string) => `${skillName}/${path}`;

/** `versions` must be ordered newest first, as the server returns them. */
export function diffAgainstApproved(
  versions: AdminSkillVersionDto[],
  target: AdminSkillVersionDto
): VersionDiff {
  const baseline = versions.find((v) => v.id !== target.id && v.status === "ACTIVE");
  const before = new Map(
    (baseline ? filesOf(baseline) : []).map((e) => [keyOf(e.skillName, e.file.path), e])
  );
  const changes = new Map<string, FileChange>();
  for (const { skillName, file } of filesOf(target)) {
    const key = keyOf(skillName, file.path);
    const old = before.get(key)?.file;
    changes.set(
      key,
      !old
        ? "added"
        : old.sha256 !== file.sha256 || old.executable !== file.executable
          ? "changed"
          : "same"
    );
  }
  const removed = [...before.entries()]
    .filter(([key]) => !changes.has(key))
    .map(([, e]) => ({ skillName: e.skillName, path: e.file.path }));
  const values = [...changes.values()];
  return {
    baseline,
    changeOf: (skillName, path) => changes.get(keyOf(skillName, path)) ?? "same",
    removed,
    counts: {
      added: values.filter((c) => c === "added").length,
      changed: values.filter((c) => c === "changed").length,
      removed: removed.length,
    },
  };
}

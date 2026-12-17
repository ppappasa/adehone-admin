#!/usr/bin/env node
/**
 * Generates deterministic Orca skill bundle v1 reference fixtures (valid + invalid cases)
 * for cross-language verification of the Rust `synapse-lab-skill-package` crate.
 *
 * Rules follow `docs/architecture.md` §4.5 (Orca `schemaVersion 1`).
 */
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const OUT_DIR = path.join(__dirname, "fixtures", "skill-package");
fs.mkdirSync(OUT_DIR, { recursive: true });

function sha256Hex(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

function classify(buf) {
  if (buf.includes(0)) return "binary";
  try {
    new TextDecoder("utf-8", { fatal: true }).decode(buf);
    return "text";
  } catch {
    return "binary";
  }
}

function identitySha256(buf, executable, classification) {
  if (executable || classification !== "text") {
    return sha256Hex(buf);
  }
  let text = buf.toString("utf8");
  if (text.startsWith("\uFEFF")) {
    text = text.slice(1);
  }
  text = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  return sha256Hex(Buffer.from(text, "utf8"));
}

function compareUtf16(a, b) {
  if (a < b) return -1;
  if (a > b) return 1;
  return 0;
}

function makeUstarHeader({ name, size, mode = 0o644, typeflag = "0", corruptChecksum = false }) {
  const header = Buffer.alloc(512, 0);
  let headerName = name;
  let prefix = "";
  const nameBytes = Buffer.from(name, "utf8");
  if (nameBytes.length > 100) {
    const slash = name.lastIndexOf("/");
    if (slash <= 0) throw new Error(`path too long for ustar: ${name}`);
    prefix = name.slice(0, slash);
    headerName = name.slice(slash + 1);
  }
  Buffer.from(headerName, "utf8").copy(header, 0);
  header.write(mode.toString(8).padStart(7, "0") + "\0", 100, "ascii");
  header.write("0000000\0", 108, "ascii");
  header.write("0000000\0", 116, "ascii");
  header.write(size.toString(8).padStart(11, "0") + "\0", 124, "ascii");
  header.write("00000000000\0", 136, "ascii");
  header.fill(0x20, 148, 156); // checksum placeholder
  header.write(typeflag, 156, "ascii");
  header.write("ustar\0", 257, "ascii");
  header.write("00", 263, "ascii");
  if (prefix) {
    Buffer.from(prefix, "utf8").copy(header, 345);
  }
  let sum = 0;
  for (let i = 0; i < 512; i++) sum += header[i];
  if (corruptChecksum) sum += 1;
  header.write(sum.toString(8).padStart(6, "0") + "\0 ", 148, "ascii");
  return header;
}

function buildTar(entries, { trailingBytes = null } = {}) {
  const chunks = [];
  for (const entry of entries) {
    const data = entry.data ?? Buffer.alloc(0);
    chunks.push(
      makeUstarHeader({
        name: entry.path,
        size: data.length,
        mode: entry.mode ?? (entry.executable ? 0o755 : 0o644),
        typeflag: entry.typeflag ?? "0",
        corruptChecksum: entry.corruptChecksum ?? false,
      })
    );
    chunks.push(data);
    const rem = data.length % 512;
    if (rem !== 0) {
      chunks.push(Buffer.alloc(512 - rem, 0));
    }
  }
  chunks.push(Buffer.alloc(1024, 0)); // two 512-byte zero blocks
  if (trailingBytes) {
    chunks.push(trailingBytes);
  }
  return Buffer.concat(chunks);
}

function gzipDeterministic(buf) {
  return zlib.gzipSync(buf, { level: 0 });
}

function buildValidBundle({
  packageId = "pkg_01JSYNLAB001",
  versionId = "ver_01JSYNLAB001",
  bundleName = "corp.dev-tools",
  description = "Internal corporate developer skills bundle",
  skillsSpec,
  mutateManifest = null,
  mutateEntries = null,
  tarOptions = {},
}) {
  const sortedSkills = [...skillsSpec].sort((a, b) => compareUtf16(a.name, b.name));
  const manifestSkills = [];
  const tarEntries = [];

  for (const s of sortedSkills) {
    const sortedFiles = [...s.files].sort((a, b) => compareUtf16(a.path, b.path));
    const manifestFiles = [];
    for (const f of sortedFiles) {
      const data = Buffer.isBuffer(f.data) ? f.data : Buffer.from(f.data, "utf8");
      const executable = Boolean(f.executable);
      const classification = classify(data);
      const sha256 = sha256Hex(data);
      const idSha = identitySha256(data, executable, classification);
      manifestFiles.push({
        path: f.path,
        size: data.length,
        executable,
        classification,
        sha256,
        identitySha256: idSha,
      });
      tarEntries.push({
        path: `skills/${s.name}/${f.path}`,
        executable,
        data,
        typeflag: f.typeflag ?? "0",
        corruptChecksum: f.corruptChecksum ?? false,
      });
    }
    const digestInput = manifestFiles.map((f) => ({
      path: f.path,
      executable: f.executable,
      classification: f.classification,
      identitySha256: f.identitySha256,
    }));
    const digest = sha256Hex(Buffer.from(JSON.stringify(digestInput), "utf8"));
    manifestSkills.push({
      id: s.id,
      name: s.name,
      description: s.description,
      digest,
      files: manifestFiles,
    });
  }

  const bundleDigestInput = manifestSkills.map((s) => ({
    id: s.id,
    name: s.name,
    digest: s.digest,
  }));
  const bundleDigest = sha256Hex(Buffer.from(JSON.stringify(bundleDigestInput), "utf8"));

  const pluginJson = { name: bundleName, version: versionId, description };
  let manifest = {
    schemaVersion: 1,
    packageId,
    versionId,
    bundleName,
    description,
    createdAt: "2026-12-01T00:00:00Z",
    skills: manifestSkills,
    bundleDigest,
  };
  if (mutateManifest) {
    manifest = mutateManifest(manifest);
  }

  let allEntries = [
    { path: "plugin.json", data: Buffer.from(JSON.stringify(pluginJson), "utf8") },
    {
      path: "dev.orca.skill-sharing/manifest.json",
      data: Buffer.from(JSON.stringify(manifest), "utf8"),
    },
    ...tarEntries,
  ];
  if (mutateEntries) {
    allEntries = mutateEntries(allEntries);
  }

  const tar = buildTar(allEntries, tarOptions);
  return {
    gz: gzipDeterministic(tar),
    manifest,
  };
}

const baseSkills = [
  {
    id: "sk_alpha_01",
    name: "alpha-helper",
    description: "Alpha helper skill",
    files: [
      {
        path: "SKILL.md",
        // UTF-8 BOM + CRLF to verify identitySha256 normalization
        data: Buffer.from("\uFEFF---\r\nname: alpha-helper\r\ndescription: Alpha\r\n---\r\n# Alpha\r\n", "utf8"),
      },
      {
        path: "scripts/run.sh",
        executable: true,
        // Executable text must hash raw bytes without LF normalization
        data: Buffer.from("#!/bin/sh\r\necho hi\r\n", "utf8"),
      },
      {
        path: "assets/logo.bin",
        data: Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x00, 0x01, 0x02]),
      },
      // UTF-16 sorting edge case: U+1F600 (0xD83D 0xDE00) < U+E000 (0xE000) in UTF-16,
      // whereas UTF-8 bytes 0xEE < 0xF0 sort in the opposite order.
      {
        path: "notes/\u{1F600}.txt",
        data: "surrogate pair first in UTF-16\n",
      },
      {
        path: "notes/\uE000.txt",
        data: "BMP private use second in UTF-16\n",
      },
    ],
  },
  {
    id: "sk_beta_02",
    name: "beta-lint",
    description: "Beta linter skill",
    files: [
      {
        path: "SKILL.md",
        data: "---\nname: beta-lint\n---\n# Beta\n",
      },
    ],
  },
];

const catalog = [];

function writeFixture(filename, buf, meta) {
  fs.writeFileSync(path.join(OUT_DIR, filename), buf);
  catalog.push({ filename, ...meta });
}

// 1. Valid multi-skill bundle
{
  const { gz, manifest } = buildValidBundle({ skillsSpec: baseSkills });
  writeFixture("valid-multi-skill.tar.gz", gz, {
    expectValid: true,
    packageId: manifest.packageId,
    versionId: manifest.versionId,
    bundleName: manifest.bundleName,
    bundleDigest: manifest.bundleDigest,
    archiveSha256: sha256Hex(gz),
    skillDigests: Object.fromEntries(manifest.skills.map((s) => [s.name, s.digest])),
  });
}

// 2. Invalid: entry order swapped (manifest before plugin)
{
  const { gz } = buildValidBundle({
    skillsSpec: [baseSkills[1]],
    mutateEntries: (entries) => [entries[1], entries[0], ...entries.slice(2)],
  });
  writeFixture("invalid-entry-order.tar.gz", gz, {
    expectValid: false,
    expectedError: "EntryOrderMismatch",
  });
}

// 3. Invalid: unknown extra field in manifest.json (strict schema)
{
  const { gz } = buildValidBundle({
    skillsSpec: [baseSkills[1]],
    mutateManifest: (m) => ({ ...m, department: "engineering" }),
  });
  writeFixture("invalid-extra-manifest-field.tar.gz", gz, {
    expectValid: false,
    expectedError: "InvalidManifestJson",
  });
}

// 4. Invalid: corrupted tar header checksum
{
  const { gz } = buildValidBundle({
    skillsSpec: [
      {
        ...baseSkills[1],
        files: [{ ...baseSkills[1].files[0], corruptChecksum: true }],
      },
    ],
  });
  writeFixture("invalid-tar-checksum.tar.gz", gz, {
    expectValid: false,
    expectedError: "TarChecksumMismatch",
  });
}

// 5. Invalid: symlink entry in tar
{
  const { gz } = buildValidBundle({
    skillsSpec: [
      {
        ...baseSkills[1],
        files: [{ ...baseSkills[1].files[0], typeflag: "2" }],
      },
    ],
  });
  writeFixture("invalid-symlink.tar.gz", gz, {
    expectValid: false,
    expectedError: "NonRegularEntry",
  });
}

// 6. Invalid: trailing non-zero data after tar end-of-archive zero blocks
{
  const { gz } = buildValidBundle({
    skillsSpec: [baseSkills[1]],
    tarOptions: { trailingBytes: Buffer.alloc(512, 0x41) },
  });
  writeFixture("invalid-trailing-data.tar.gz", gz, {
    expectValid: false,
    expectedError: "TrailingTarData",
  });
}

// 7. Invalid: OS metadata file (.DS_Store)
{
  const { gz } = buildValidBundle({
    skillsSpec: [
      {
        ...baseSkills[1],
        files: [
          ...baseSkills[1].files,
          { path: ".DS_Store", data: "mac metadata" },
        ],
      },
    ],
  });
  writeFixture("invalid-os-metadata.tar.gz", gz, {
    expectValid: false,
    expectedError: "ForbiddenOsMetadata",
  });
}

// 8. Invalid: path traversal (..)
{
  const { gz } = buildValidBundle({
    skillsSpec: [
      {
        ...baseSkills[1],
        files: [
          ...baseSkills[1].files,
          { path: "../escape.txt", data: "nope" },
        ],
      },
    ],
  });
  writeFixture("invalid-path-traversal.tar.gz", gz, {
    expectValid: false,
    expectedError: "InvalidPath",
  });
}

// 9. Invalid: SKILL.md frontmatter name mismatch
{
  const { gz } = buildValidBundle({
    skillsSpec: [
      {
        id: "sk_bad_fm",
        name: "beta-lint",
        description: "Mismatched frontmatter",
        files: [{ path: "SKILL.md", data: "---\nname: wrong-name\n---\n" }],
      },
    ],
  });
  writeFixture("invalid-skill-md-mismatch.tar.gz", gz, {
    expectValid: false,
    expectedError: "InvalidSkillMdFrontmatter",
  });
}

// 10. Invalid: UTF-8 sort order instead of UTF-16 sort order (both manifest & tar sorted in UTF-8 order)
{
  const { gz } = buildValidBundle({
    skillsSpec: [baseSkills[0]],
    mutateManifest: (m) => {
      const files = [...m.skills[0].files];
      const idxEmoji = files.findIndex((f) => f.path.includes("\u{1F600}"));
      const idxBmp = files.findIndex((f) => f.path.includes("\uE000"));
      [files[idxEmoji], files[idxBmp]] = [files[idxBmp], files[idxEmoji]];
      return {
        ...m,
        skills: [{ ...m.skills[0], files }],
      };
    },
    mutateEntries: (entries) => {
      const next = [...entries];
      const idxEmoji = next.findIndex((e) => e.path.includes("\u{1F600}"));
      const idxBmp = next.findIndex((e) => e.path.includes("\uE000"));
      [next[idxEmoji], next[idxBmp]] = [next[idxBmp], next[idxEmoji]];
      return next;
    },
  });
  writeFixture("invalid-utf8-sort-order.tar.gz", gz, {
    expectValid: false,
    expectedError: "FilesNotSorted",
  });
}

// 11. Invalid: Windows reserved filename
{
  const { gz } = buildValidBundle({
    skillsSpec: [
      {
        ...baseSkills[1],
        files: [
          ...baseSkills[1].files,
          { path: "sub/CON.txt", data: "reserved" },
        ],
      },
    ],
  });
  writeFixture("invalid-windows-reserved.tar.gz", gz, {
    expectValid: false,
    expectedError: "InvalidPath",
  });
}

// 12. Invalid: case-insensitive duplicate path
{
  const { gz } = buildValidBundle({
    skillsSpec: [
      {
        ...baseSkills[1],
        files: [
          ...baseSkills[1].files,
          { path: "Notes.txt", data: "upper" },
          { path: "notes.txt", data: "lower" },
        ],
      },
    ],
  });
  writeFixture("invalid-case-collision.tar.gz", gz, {
    expectValid: false,
    expectedError: "CaseInsensitiveDuplicatePath",
  });
}

// 13. Invalid: zip bomb (>40 MiB expanded zeros compressed to ~41 KiB)
{
  const bomb = zlib.gzipSync(Buffer.alloc(41 * 1024 * 1024, 0), { level: 9 });
  writeFixture("invalid-zip-bomb.tar.gz", bomb, {
    expectValid: false,
    expectedError: "ExpandedTooLarge",
  });
}

fs.writeFileSync(
  path.join(OUT_DIR, "expected.json"),
  JSON.stringify({ schemaVersion: 1, fixtures: catalog }, null, 2) + "\n"
);

console.log(`Generated ${catalog.length} fixtures in ${OUT_DIR}`);

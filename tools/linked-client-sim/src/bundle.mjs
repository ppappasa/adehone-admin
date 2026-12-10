// 시험용 Orca 스킬 번들(schemaVersion 1)을 메모리에서 만든다. 규칙은 docs/architecture.md 4.5와
// contract/generate-fixtures.mjs를 따른다. 서버는 예약한 skillId·versionId·이름과 같은지 확인한다.
import crypto from "node:crypto";
import zlib from "node:zlib";

const sha256Hex = (buf) => crypto.createHash("sha256").update(buf).digest("hex");
const compareUtf16 = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

function classify(buf) {
  if (buf.includes(0)) return "binary";
  try { new TextDecoder("utf-8", { fatal: true }).decode(buf); return "text"; } catch { return "binary"; }
}

function identitySha256(buf, executable, classification) {
  if (executable || classification !== "text") return sha256Hex(buf);
  let text = buf.toString("utf8");
  if (text.startsWith("﻿")) text = text.slice(1);
  return sha256Hex(Buffer.from(text.replace(/\r\n/g, "\n").replace(/\r/g, "\n"), "utf8"));
}

function ustarHeader(name, size, executable) {
  const header = Buffer.alloc(512, 0);
  let short = name; let prefix = "";
  if (Buffer.byteLength(name) > 100) { const slash = name.lastIndexOf("/"); prefix = name.slice(0, slash); short = name.slice(slash + 1); }
  Buffer.from(short, "utf8").copy(header, 0);
  header.write(`${(executable ? 0o755 : 0o644).toString(8).padStart(7, "0")}\0`, 100, "ascii");
  header.write("0000000\0", 108, "ascii");
  header.write("0000000\0", 116, "ascii");
  header.write(`${size.toString(8).padStart(11, "0")}\0`, 124, "ascii");
  header.write("00000000000\0", 136, "ascii");
  header.fill(0x20, 148, 156);
  header.write("0", 156, "ascii");
  header.write("ustar\0", 257, "ascii");
  header.write("00", 263, "ascii");
  if (prefix) Buffer.from(prefix, "utf8").copy(header, 345);
  let sum = 0; for (const b of header) sum += b;
  header.write(`${sum.toString(8).padStart(6, "0")}\0 `, 148, "ascii");
  return header;
}

function tar(entries) {
  const chunks = [];
  for (const { path, data, executable } of entries) {
    chunks.push(ustarHeader(path, data.length, executable), data);
    if (data.length % 512) chunks.push(Buffer.alloc(512 - (data.length % 512), 0));
  }
  chunks.push(Buffer.alloc(1024, 0));
  return Buffer.concat(chunks);
}

/**
 * @param {{skillId:string, versionId:string, bundleName:string, description:string,
 *   skills:{id:string, name:string, description:string, files:{path:string, data:string|Buffer, executable?:boolean}[]}[]}} spec
 * @returns {Buffer} gzip으로 묶은 tar
 */
export function buildBundle({ skillId, versionId, bundleName, description, skills }) {
  const manifestSkills = [];
  const fileEntries = [];
  for (const s of [...skills].sort((a, b) => compareUtf16(a.name, b.name))) {
    const files = [];
    for (const f of [...s.files].sort((a, b) => compareUtf16(a.path, b.path))) {
      const data = Buffer.isBuffer(f.data) ? f.data : Buffer.from(f.data, "utf8");
      const executable = Boolean(f.executable);
      const classification = classify(data);
      files.push({ path: f.path, size: data.length, executable, classification, sha256: sha256Hex(data), identitySha256: identitySha256(data, executable, classification) });
      fileEntries.push({ path: `skills/${s.name}/${f.path}`, data, executable });
    }
    const digest = sha256Hex(Buffer.from(JSON.stringify(files.map(({ path, executable, classification, identitySha256: id }) => ({ path, executable, classification, identitySha256: id }))), "utf8"));
    manifestSkills.push({ id: s.id, name: s.name, description: s.description, digest, files });
  }
  const bundleDigest = sha256Hex(Buffer.from(JSON.stringify(manifestSkills.map(({ id, name, digest }) => ({ id, name, digest }))), "utf8"));
  const manifest = {
    schemaVersion: 1, packageId: skillId, versionId, bundleName, description,
    createdAt: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"), skills: manifestSkills, bundleDigest,
  };
  const plugin = { name: bundleName, version: versionId, description };
  return zlib.gzipSync(tar([
    { path: "plugin.json", data: Buffer.from(JSON.stringify(plugin), "utf8") },
    { path: "dev.orca.skill-sharing/manifest.json", data: Buffer.from(JSON.stringify(manifest), "utf8") },
    ...fileEntries,
  ]));
}

/**
 * gzip으로 묶은 tar에서 파일 하나를 꺼낸다(설치 검증용). 없으면 null.
 * @param {Buffer} archive
 * @param {string} wanted
 */
export function readArchiveFile(archive, wanted) {
  const tarball = zlib.gunzipSync(archive);
  for (let at = 0; at + 512 <= tarball.length;) {
    const header = tarball.subarray(at, at + 512);
    if (header.every((b) => b === 0)) break;
    const field = (from, len) => header.subarray(from, from + len).toString("utf8").replace(/\0.*$/s, "");
    const prefix = field(345, 155);
    const name = prefix ? `${prefix}/${field(0, 100)}` : field(0, 100);
    const size = parseInt(field(124, 12).trim() || "0", 8);
    const start = at + 512;
    if (name === wanted) return tarball.subarray(start, start + size);
    at = start + Math.ceil(size / 512) * 512;
  }
  return null;
}

/** 번들의 매니페스트(dev.orca.skill-sharing/manifest.json). */
export function readManifest(archive) {
  const raw = readArchiveFile(archive, "dev.orca.skill-sharing/manifest.json");
  return raw ? JSON.parse(raw.toString("utf8")) : null;
}

export { sha256Hex };

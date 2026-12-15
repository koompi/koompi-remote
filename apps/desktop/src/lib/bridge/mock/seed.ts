import type { Contact, OsPermissions, RecentSession, Settings } from "../contract";
import type { MockFile } from "./transfers";
import { DEFAULT_LANGUAGE } from "../contract";

export const MOCK_PASSWORD = "koompi";

/** Special addresses that drive the mock's scenarios. */
export const SCENARIO = {
  offline: "999999999",
  password: "222222222",
  reject: "333333333",
  drop: "444444444",
  viewOnly: "555555555",
  /** fails with identity_changed until forget_peer_key */
  identity: "666666666",
} as const;

const NAMES = [
  "Sokha's MacBook",
  "Vanna — KOOMPI E13",
  "Lab PC 7",
  "Bopha's iMac",
  "Reception desk",
  "Build server",
  "Classroom 2B",
  "Chenda's ThinkPad",
];
const OSES = ["macOS 15.2", "KOOMPI OS 3.1", "Windows 11", "Ubuntu 24.04", "macOS 14.6"];

function hash(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

export function fakePeerName(peerId: string): string {
  return NAMES[hash(peerId) % NAMES.length];
}

export function fakePeerOs(peerId: string): string {
  return OSES[hash(peerId + "os") % OSES.length];
}

export function randomPeerId(): string {
  let id = String(1 + Math.floor(Math.random() * 9));
  for (let i = 0; i < 8; i++) id += Math.floor(Math.random() * 10);
  return id;
}

export function randomFingerprint(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return hex.match(/.{4}/g)?.join(" ") ?? hex;
}

export function defaultSettings(): Settings {
  return {
    displayName: "Studio MacBook",
    server: "wss://koompiremote-nid5.public.koompi.cloud",
    unattendedPasswordSet: false,
    alwaysAsk: false,
    // New installs allow file transfer (docs/ARCHITECTURE.md §3.1).
    defaultPermissions: { view: true, controlInput: true, clipboard: true, fileTransfer: true },
    quality: "balanced",
    theme: "system",
    language: DEFAULT_LANGUAGE,
    acceptIncoming: true,
    // Anonymous usage counts: on by default (docs/ARCHITECTURE.md §5.6).
    usageCounts: true,
  };
}

export function defaultOsPermissions(): OsPermissions {
  return { screenRecording: "not_determined", accessibility: "denied" };
}

const HOUR = 3_600_000;

export function seedContacts(): Contact[] {
  const now = Date.now();
  return [
    { peerId: "482113907", alias: "Office iMac", tags: ["Office"], favorite: true, lastConnectedMs: now - 2 * HOUR },
    { peerId: "731554208", alias: "Dara's laptop", tags: ["Family"], favorite: true, lastConnectedMs: now - 30 * HOUR },
    { peerId: "205667341", alias: "Lab PC 3", tags: ["Lab", "School"], favorite: false, lastConnectedMs: now - 6 * 24 * HOUR },
    { peerId: "619042775", alias: "Front desk", tags: ["Office"], favorite: false, lastConnectedMs: null },
    { peerId: SCENARIO.password, alias: "Server room (password)", tags: ["Lab"], favorite: false, lastConnectedMs: null },
  ];
}

/** Small fake desktop screenshot for recent-session cards. */
export function makeThumbnail(seed: string, title: string): string | null {
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = 320;
  canvas.height = 200;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  const hue = hash(seed) % 360;
  ctx.fillStyle = `hsl(${hue} 32% 26%)`;
  ctx.fillRect(0, 0, 320, 200);
  ctx.fillStyle = `hsl(${hue} 30% 18%)`;
  ctx.fillRect(0, 0, 320, 10);
  ctx.fillStyle = "#f4f6f8";
  ctx.fillRect(28, 30, 190, 120);
  ctx.fillStyle = "#dfe4ea";
  ctx.fillRect(28, 30, 190, 14);
  ctx.fillStyle = `hsl(${(hue + 160) % 360} 45% 55%)`;
  ctx.fillRect(40, 56, 80, 50);
  ctx.fillStyle = "#c7ced6";
  for (let i = 0; i < 4; i++) ctx.fillRect(130, 58 + i * 12, 76 - i * 10, 6);
  ctx.fillStyle = "#eef1f4";
  ctx.fillRect(160, 96, 140, 84);
  ctx.fillStyle = "#3a4654";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.fillText(title.slice(0, 22), 168, 114);
  return canvas.toDataURL("image/jpeg", 0.72);
}

export function seedRecent(): RecentSession[] {
  const now = Date.now();
  return [
    { peerId: "482113907", peerName: "Office iMac", os: "macOS 15.2", lastConnectedMs: now - 2 * HOUR, thumbnail: makeThumbnail("482113907", "Quarterly report.xlsx"), online: true },
    { peerId: "731554208", peerName: "Dara's laptop", os: "Windows 11", lastConnectedMs: now - 30 * HOUR, thumbnail: makeThumbnail("731554208", "Photos"), online: true },
    { peerId: "880312446", peerName: "Classroom 2B", os: "KOOMPI OS 3.1", lastConnectedMs: now - 3 * 24 * HOUR, thumbnail: makeThumbnail("880312446", "Lesson slides"), online: false },
    { peerId: "205667341", peerName: "Lab PC 3", os: "Ubuntu 24.04", lastConnectedMs: now - 6 * 24 * HOUR, thumbnail: null, online: false },
  ];
}

const KB = 1024;
const MB = 1024 * KB;

/** What the pretend file picker returns, in turn (`choose_files_to_send`). */
export const PICKED_FILES: MockFile[][] = [
  [
    { name: "Quarterly report.pdf", size: Math.round(2.4 * MB) },
    { name: "Screenshot 2026-12-11 at 10.42.png", size: 860 * KB },
  ],
  [
    { name: "Ministry of Education – school ICT inventory, Kampong Cham province (final version).xlsx", size: Math.round(1.3 * MB) },
    { name: "Printer driver.zip", size: Math.round(14.6 * MB) },
    { name: "notes.txt", size: 3 * KB },
  ],
];

/** Files the other side sends, in turn (`peerSendsFile`). */
export const PEER_FILES: MockFile[] = [
  { name: "Lesson plan week 12.pdf", size: Math.round(1.8 * MB) },
  { name: "Photo from Sokha.jpg", size: Math.round(3.4 * MB) },
  { name: "Grade report – Term 1.xlsx", size: 220 * KB },
  { name: "Setup guide.docx", size: Math.round(6.2 * MB) },
];

/** A stable pretend size for a dropped path (the mock can't read the disk). */
export function fakeFileSize(name: string): number {
  return 40 * KB + (hash(name) % (9 * MB));
}

/**
 * Report a Problem… in the browser mock: the same report shape Rust builds
 * (src-tauri/src/problems.rs, docs/ARCHITECTURE.md §5.7) from made-up facts,
 * and a queue in localStorage. "Sent" while the mock is online, otherwise
 * queued and sent on the next preview or Send once it is online again.
 * Nothing leaves the browser.
 */
import type { Language, ProblemDraft, ProblemPreview, ProblemSendResult, ShownError } from "../contract";
import { load, save } from "./storage";

const DESTINATION = "https://dash.lab.koompi.com/api/public/problems";
const MAX_WAITING = 20;
const KEEP_MS = 30 * 86_400_000;

interface Waiting {
  queuedMs: number;
  report: Report;
}

interface Report {
  schema: 1;
  id: string;
  product: "remote";
  written: string;
  language: Language;
  what: string;
  contact: string;
  app: { version: string; os: string; arch: string };
  details: [string, string][];
}

export interface MockFacts {
  version: string;
  language: Language;
  unattended: boolean;
  remoteId: string | null;
  online: boolean;
}

function utc(ms: number) {
  return new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");
}

/** One "HH:MM text" row per error, the newest 8, in UTC like `written` (Rust also hides Remote IDs). */
function lastErrors(errors: ShownError[], written: number): string[] {
  const day = (ms: number) => utc(ms).slice(0, 10);
  const rows = errors
    .map((e) => ({ at: e.atMs, text: e.text.replace(/\s+/g, " ").trim() }))
    .filter((e) => e.text)
    .slice(-8)
    .map((e) => {
      const time = day(e.at) === day(written) ? utc(e.at).slice(11, 16) : utc(e.at).slice(5, 16).replace("T", " ");
      const text = [...e.text].length > 120 ? `${[...e.text].slice(0, 119).join("")}…` : e.text;
      return `${time} ${text}`;
    });
  return rows.length ? rows : ["none"];
}

export class MockProblems {
  private draftId: string | null = null;

  private queue(): Waiting[] {
    return load<Waiting[]>("problems", () => []).filter((w) => Date.now() - w.queuedMs <= KEEP_MS);
  }

  private build(draft: ProblemDraft, facts: MockFacts, written: number): Report {
    this.draftId ??= crypto.randomUUID();
    const details: [string, string][] = [
      ["Connection failures (7 days)", "peer_offline × 2"],
      ["Relay", "used by 3 of 3 sessions in 7 days"],
      ["Unattended access", facts.unattended ? "on" : "off"],
      ...lastErrors(draft.lastErrors, written).map((row): [string, string] => ["Last errors", row]),
    ];
    if (draft.includeRemoteId && facts.remoteId) details.push(["Remote ID", facts.remoteId]);
    return {
      schema: 1,
      id: this.draftId,
      product: "remote",
      written: utc(written),
      language: facts.language,
      what: draft.what.replace(/\r\n?/g, "\n").trim(),
      contact: draft.contact.replace(/\s+/g, " ").trim(),
      app: { version: facts.version, os: "macOS 15.2 (mock)", arch: "aarch64" },
      details,
    };
  }

  /** Online: everything waiting is "sent". */
  private flush(online: boolean): Waiting[] {
    const waiting = online ? [] : this.queue();
    save("problems", waiting);
    return waiting;
  }

  preview(draft: ProblemDraft, facts: MockFacts): ProblemPreview {
    const waiting = this.flush(facts.online);
    return {
      report: JSON.stringify(this.build(draft, facts, Date.now()), null, 2),
      sends: true,
      destination: DESTINATION,
      waiting: waiting.length,
    };
  }

  send(draft: ProblemDraft, facts: MockFacts): ProblemSendResult {
    if (!draft.what.trim()) throw new Error("Describe what happened.");
    const report = this.build(draft, facts, Date.now());
    this.draftId = null;
    save("problems", [...this.queue(), { queuedMs: Date.now(), report }].slice(-MAX_WAITING));
    console.info("[mock] problem report", report);
    return this.flush(facts.online).length === 0 ? "sent" : "queued";
  }
}

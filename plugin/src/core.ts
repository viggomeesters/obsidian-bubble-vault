// The Rust core, compiled to WebAssembly and inlined into main.js.
import base64 from "./wasm-gen/core_bg_wasm";
import * as wasm from "./wasm-gen/core.js";

let ready = false;

function init(): typeof wasm {
  if (!ready) {
    const text = atob(base64);
    const bytes = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
    wasm.initSync({ module: bytes });
    ready = true;
  }
  return wasm;
}

export interface ProfileInfo {
  author: string;
  heading: string;
  dayCallout: string;
  messageCallout: string;
  /** The source on the bubbles the task commands write (status, plan, deadline). */
  statusSource: string;
  /** Language of fixed labels: "en" or "nl". */
  locale: "en" | "nl";
  inbox: string;
  system: string;
  /** The templates folder; empty when the profile names none. */
  templates: string;
  taskField: string;
  /** `closed` marks a finished state, such as done or cancelled. */
  taskStates: { id: string; label: string; closed: boolean }[];
  noteSource: string;
  taskSource: string;
  bookmarkSource: string;
  planField: string;
  deadlineField: string;
  /** The state Wait sets. */
  waitingState: string;
  /** Wait plans the task this many days ahead. */
  waitingDays: number;
  /** Day shifts (+1, +3, Wait) count workdays (Mon–Fri) instead of days. */
  workdays: boolean;
  /** The one Lucide icon of every navigation tile. */
  navigationTileIcon: string;
  /** The notes and Bases of the wiki templates' reference wikis (`bases_from`). */
  referenceFiles: string[];
}

/** A relative plan date. */
export type Shift =
  | "today"
  | "tomorrow"
  | "+3"
  | "next-workday"
  | "next-monday"
  | "weekend"
  | "next-week"
  | "wait";

/** Review groups: no dossier or plan date, plan date past, plan date today. */
export type ReviewGroup = "incomplete" | "overdue" | "today";

/** Task values of one note; missing values are null. */
export interface TaskInfo {
  isTask: boolean;
  state: string | null;
  status: string | null;
  plan: string | null;
  deadline: string | null;
}

export interface TaskFromNote {
  path: string;
  content: string;
  before: string;
  after: string;
}

/** The navigation page that should list a new wiki, and the tile's title. */
export type AddTile = { page: string; title: string };

/** The files Add makes: `path` is the new note to open. */
export type AddPlan = { path: string; changes: Change[]; tile: AddTile | null };

/** One planned change of a fix, as the core describes it. */
export type Change =
  | { op: "create"; path: string; content: string }
  | { op: "replace"; path: string; before: string; after: string }
  | { op: "rename"; from: string; to: string }
  | { op: "delete-empty-folder"; path: string }
  /** A file from outside the vault; only `bvault` applies it. */
  | { op: "copy"; from: string; to: string; size: number; sha256: string };

export interface Finding {
  id: string;
  rule: string;
  path: string;
  /** One-based line inside the note, or null. */
  line: number | null;
  message: string;
  /** The rule is in fix mode: "Fix all" applies this fix. */
  auto: boolean;
  fix: Change[] | null;
}

/** What the rules look at; `notes` holds only the notes to check. */
export interface Snapshot {
  entries: { path: string; kind: "file" | "folder" }[];
  notes: Record<string, string>;
  today: string;
  /** Local time as YYYY-MM-DDTHH:MM, to stamp bubbles a fix writes. */
  now?: string;
  /** The vault folder on disk, for Finder links. */
  base?: string;
  /** The enabled CSS snippets, by vault path. */
  snippets?: Record<string, string>;
  /** `.base` files next to the wikis in scope and of the reference wikis, by vault path. */
  bases?: Record<string, string>;
  /** Wikis outside `notes`, reduced by `peerText`, for a note or folder check. */
  peers?: Record<string, string>;
}

/** Who owns an event, and where it can go. */
export interface NoteOwners {
  owner: string | null;
  owners: string[];
  dossiers: string;
}

export type AddTarget = "wiki" | "event" | "bubble";
export type NoteKind = "navigation" | "wiki" | "event" | "daily";

export type SettingValue = string | boolean | string[];

export interface ProfileSettings {
  values: Record<string, SettingValue>;
  defaults: Record<string, SettingValue>;
  rules: string[];
  states: string[];
}

export const core = {
  check(toml: string, snapshot: Snapshot): Finding[] {
    return JSON.parse(init().check(toml, JSON.stringify(snapshot))) as Finding[];
  },
  /**
   * Why a fix may not run: its result would hold a finding no fix resolves.
   * Null when it may. The snapshot needs the notes the fix writes.
   */
  fixGuard(toml: string, snapshot: Snapshot, changes: Change[]): string | null {
    return init().fixGuard(toml, JSON.stringify(snapshot), JSON.stringify(changes)) ?? null;
  },
  /** A wiki reduced to its `category` and project-meta bars, for `Snapshot.peers`. */
  peerText(text: string): string {
    return init().peerText(text);
  },
  /** Whether each note is a wiki, as `noteKind` says it, with one profile parse. */
  areWikis(toml: string, paths: string[]): boolean[] {
    return Array.from(init().areWikis(toml, JSON.stringify(paths)), (b) => b === 1);
  },
  /** The kind of a folder note, or null for other notes. */
  noteKind(toml: string, path: string): NoteKind | null {
    return (init().noteKind(toml, path) || null) as NoteKind | null;
  },
  /** What Add makes for the note: "wiki", "event", "bubble", or null. */
  addTarget(toml: string, path: string): AddTarget | null {
    return (init().addTarget(toml, path) || null) as AddTarget | null;
  },
  planAdd(
    toml: string,
    path: string,
    text: string,
    at: string,
    id: string,
    taken: string[],
    base?: string,
    files?: Record<string, string>,
  ): { bubble: true } | AddPlan {
    const json = files ? JSON.stringify(files) : undefined;
    return JSON.parse(init().planAdd(toml, path, text, at, id, taken, base, json)) as
      | { bubble: true }
      | AddPlan;
  },
  /** The change that lists `note` on the navigation page, or null when it already does. */
  addTile(page: string, text: string, note: string, title: string): Change | null {
    return JSON.parse(init().addTile(page, text, note, title)) as Change | null;
  },
  loadProfile(toml: string): ProfileInfo {
    return JSON.parse(init().loadProfile(toml)) as ProfileInfo;
  },
  /** The plugin API's new event (`api::plan_event`); `request` is JSON from `eventJson`. */
  planEvent(toml: string, request: string, taken: string[], files: string[]): { path: string; content: string } {
    return JSON.parse(init().planEvent(toml, request, taken, files)) as { path: string; content: string };
  },
  /** A human bubble by `author` (empty: the profile's author). */
  addBubbleBy(toml: string, note: string, at: string, text: string, source: string, author: string): string {
    return init().addBubbleBy(toml, note, at, text, source, author);
  },
  addBubble(toml: string, note: string, at: string, text: string, source: string): string {
    return init().addBubble(toml, note, at, text, source, false);
  },
  looseCount(toml: string, path: string, note: string, at: string, source: string): number {
    return init().looseCount(toml, path, note, at, source);
  },
  noteToBubbles(
    toml: string,
    path: string,
    note: string,
    at: string,
    source: string,
    lines: [number, number] | null,
  ): { note: string; count: number } {
    const [from, to] = lines ?? [-1, -1];
    return JSON.parse(init().noteToBubbles(toml, path, note, at, source, from, to)) as {
      note: string;
      count: number;
    };
  },
  planCapture(
    toml: string,
    task: boolean,
    text: string,
    at: string,
    taken: string[],
    base?: string,
    from?: string,
    owner?: string,
  ): { path: string; content: string } {
    return JSON.parse(init().planCapture(toml, task, text, at, taken, base, from, owner)) as {
      path: string;
      content: string;
    };
  },
  /**
   * A new bookmark note in the inbox, or the note among `notes` (anywhere
   * in the vault) that has the same URL.
   */
  planBookmark(
    toml: string,
    url: string,
    title: string,
    at: string,
    taken: string[],
    base: string | undefined,
    notes: { path: string; text: string }[],
  ): { path: string; content?: string; existing: boolean } {
    return JSON.parse(
      init().planBookmark(
        toml,
        url,
        title,
        at,
        taken,
        base,
        notes.map((n) => n.path),
        notes.map((n) => n.text),
      ),
    ) as { path: string; content?: string; existing: boolean };
  },
  taskInfo(toml: string, note: string): TaskInfo {
    return JSON.parse(init().taskInfo(toml, note)) as TaskInfo;
  },
  taskStatus(toml: string, note: string, state: string, reason: string, at: string): string {
    return init().taskStatus(toml, note, state, reason, at);
  },
  /** The note converted to a task or back to a note, with a bubble that logs it. */
  taskConvert(toml: string, path: string, note: string, to: "task" | "note", owner: string, at: string): string {
    return init().taskConvert(toml, path, note, to, owner, at);
  },
  /** An empty `date` clears the field. */
  taskDate(
    toml: string,
    note: string,
    which: "plan" | "deadline",
    date: string,
    reason: string,
    at: string,
  ): string {
    return init().taskDate(toml, note, which, date, reason, at);
  },
  /** Waiting, planned `waitingDays` days after `today` (YYYY-MM-DD). */
  taskWait(toml: string, note: string, today: string, reason: string, at: string): string {
    return init().taskWait(toml, note, today, reason, at);
  },
  /** The plan date (YYYY-MM-DD) a shift from `today` lands on. */
  taskShift(toml: string, shift: Shift, today: string): string {
    return init().taskShift(toml, shift, today);
  },
  /**
   * Whether task lists leave each task out: hidden, ignored or templates
   * folders, `tasks.hide_paths` and `tasks.hide_fields` of the profile.
   */
  taskHidden(toml: string, notes: [string, Record<string, unknown>][]): boolean[] {
    return Array.from(init().taskHidden(toml, JSON.stringify(notes)), (b) => b === 1);
  },
  /** Whether each note is an event that still waits to be processed into its wiki. */
  pendingEvents(toml: string, notes: [string, Record<string, unknown>][]): boolean[] {
    return Array.from(init().pendingEvents(toml, JSON.stringify(notes)), (b) => b === 1);
  },
  /** `captureOwner` for many paths with one profile parse. */
  captureOwners(toml: string, paths: string[]): (string | null)[] {
    return JSON.parse(init().captureOwners(toml, JSON.stringify(paths))) as (string | null)[];
  },
  /** The Review group of an open task; null when it is planned later. */
  taskReview(plan: string, assigned: boolean, today: string): ReviewGroup | null {
    return (init().taskReview(plan, assigned, today) || null) as ReviewGroup | null;
  },
  taskFromNote(
    toml: string,
    sourcePath: string,
    source: string,
    lines: [number, number],
    at: string,
    files: string[],
    taken: string[],
    base?: string,
    title?: string,
    owner?: string,
  ): TaskFromNote {
    return JSON.parse(
      init().taskFromNote(
        toml, sourcePath, source, lines[0], lines[1], at, files, taken, base, title, owner,
      ),
    ) as TaskFromNote;
  },
  /** A task from typed `text`, linked from a new bubble in the source. */
  newTask(
    toml: string,
    sourcePath: string,
    source: string,
    text: string,
    at: string,
    files: string[],
    taken: string[],
    base?: string,
    owner?: string,
  ): TaskFromNote {
    return JSON.parse(
      init().newTask(toml, sourcePath, source, text, at, files, taken, base, owner),
    ) as TaskFromNote;
  },
  /** The title Task from Note proposes for the selected lines. */
  taskTitle(source: string, lines: [number, number]): string {
    return init().taskTitle(source, lines[0], lines[1]);
  },
  /** The wiki note a capture from `from` goes in; null for the inbox. */
  captureOwner(toml: string, from: string): string | null {
    return init().captureOwner(toml, from) ?? null;
  },
  planMove(toml: string, note: string, to: string, paths: string[]): { from: string; to: string } {
    return JSON.parse(init().planMove(toml, note, to, paths)) as { from: string; to: string };
  },
  /**
   * The wiki folder that owns an event or task now (null for the inbox), the
   * dossier and contact wikis it can move to, and the dossiers navigation page.
   */
  noteOwners(toml: string, note: string, paths: string[]): NoteOwners {
    return JSON.parse(init().noteOwners(toml, note, paths)) as NoteOwners;
  },
  /** The changes that move an event or task package into the wiki folder `owner`. */
  planOwnerMove(
    toml: string,
    note: string,
    text: string,
    owner: string,
    assign: boolean,
    at: string,
    paths: string[],
    base?: string,
    oldWiki?: string,
    newWiki?: string,
  ): Change[] {
    return JSON.parse(
      init().planOwnerMove(toml, note, text, owner, assign, at, paths, base, oldWiki, newWiki),
    ) as Change[];
  },
  /** The AI prompt for a wiki or an event; throws when nothing is unprocessed. */
  prompt(toml: string, snapshot: Snapshot, path: string): { text: string; wiki: string; events: string[] } {
    return JSON.parse(init().prompt(toml, JSON.stringify(snapshot), path)) as {
      text: string;
      wiki: string;
      events: string[];
    };
  },
  /** The AI prompt for every wiki with unprocessed events; `text` is "" when nothing waits. */
  wikisPrompt(toml: string, snapshot: Snapshot): { text: string; wikis: number; events: number } {
    return JSON.parse(init().wikisPrompt(toml, JSON.stringify(snapshot))) as {
      text: string;
      wikis: number;
      events: number;
    };
  },
  /** The AI prompt for one task; `wiki` is its owner, "" for the inbox. */
  taskPrompt(toml: string, base: string, path: string, wiki: string, today: string): string {
    return init().taskPrompt(toml, base, path, wiki, today);
  },
  /** The AI prompt for a group of tasks, each a `[path, wiki]` pair. */
  tasksPrompt(toml: string, base: string, tasks: [string, string][], today: string): string {
    return init().tasksPrompt(toml, base, JSON.stringify(tasks), today);
  },

  profileSettings(toml: string): ProfileSettings {
    return JSON.parse(init().profileSettings(toml)) as ProfileSettings;
  },
  /** `null` resets the key; returns the new profile text. */
  profileSet(toml: string, key: string, value: SettingValue | null): string {
    return init().profileSet(toml, key, JSON.stringify(value));
  },
  exampleProfile(): string {
    return init().exampleProfile();
  },
};

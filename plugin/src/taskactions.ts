// The task actions the cockpit and the sidebar share: the reason popup, the
// plan and status menu, Start and the AI prompt of a task. One place, so a
// button does the same wherever it is drawn. Every change goes through the
// plugin's task actions, so the core writes it and logs it as a bubble.
import { Menu, Modal, Notice, Setting, type App, type TFile } from "obsidian";
import { core, type Shift, type TaskInfo } from "./core.ts";
import type { CockpitItem } from "./cockpitlogic.ts";
import { vaultBase } from "./checker.ts";
import { pasteShots, type Shots } from "./shots.ts";
import { submitOnEnter } from "./keys.ts";
import { logError } from "./log.ts";
import { dayOf } from "./taskdates.ts";
import { noteTitle, todayText } from "./taskviews.ts";
import type BubbleVaultPlugin from "./main.ts";

/** The labels of the shared task actions; always in English, like the cockpit. */
export const ACTION_TEXT = {
  taskPrompt:
    "Copy the AI prompt: check for duplicate tasks and bundle them, then pick up this task; plan today when overdue or undated",
  taskPromptStart:
    "Copy the AI prompt and start: check for duplicate tasks and bundle them, then pick up this task; plan today when overdue or undated",
  taskPromptClosed: "Copy the AI prompt for this task",
  taskPromptCopied: "Prompt copied",
  taskPromptStarted: "Prompt copied, in progress",
  taskPromptToday: "Prompt copied, planned today",
  taskPromptReason: "Picked up with AI.",
  inbox: "Inbox",
  done: "Done",
  reopen: "Reopen",
  start: "Start: in progress, plan today when undated",
  planToday: "Plan for today",
  planMenu: "Plan…",
  startPlan: "Start or plan…",
  statusMenu: "Set the status…",
  planWeekend: "Plan for the weekend",
  planWeek: "Plan +1 week",
  wait: "Wait: set to waiting and plan later",
  more: "More actions",
  menuMonday: "Plan for next Monday",
  menuPlan: "Pick a plan date…",
  menuClearPlan: "Clear plan date",
  menuDeadline: "Set a deadline…",
  menuAssign: "Assign to a dossier…",
  menuMove: "Move to another dossier…",
  menuDetails: "Show details",
  menuHideDetails: "Hide details",
  menuOpen: "Open in a new tab",
  plan: "Plan date",
  deadline: "Deadline",
  modalCancel: "Cancel",
  reasonHint: "Why? Required. You can paste a screenshot here.",
  reasonImageFailed:
    "Bubble Vault: a screenshot could not be saved; nothing changed.",
  reasonSave: "Save",
  saved: (action: string, task: string) => `✓ ${action}: ${task}`,
  reasonRemove: "Remove screenshot",
  planDays: (n: number, workdays: boolean) =>
    `Plan +${n} ${workdays ? "workday" : "day"}${n === 1 ? "" : "s"}`,
  menuStatus: "Status",
  locale: "en-GB",
} as const;

export type ActionText = typeof ACTION_TEXT;

/** A task as the shared actions need it. */
export interface TaskRef extends CockpitItem {
  file: TFile;
  status: string;
  /** The owning wiki note, or null in the inbox. */
  owner: string | null;
}

/** A date the reason popup also asks for. */
export interface DateAsk {
  label: string;
  /** YYYY-MM-DD shown first. */
  current: string;
}

/** What the reason popup returns: the reason with screenshot embeds, and the date. */
interface Answer {
  reason: string;
  date: string;
}

/** Run an action with its element marked busy. */
export type Busy = (run: () => Promise<unknown>) => void;

/** An action that first asks why (and a date when `date` is set). */
export type Why = (
  title: string,
  run: (reason: string, date: string) => Promise<unknown>,
  date?: DateAsk,
) => () => void;

/** Ask why (and a date when `date` is set); null when cancelled. */
function ask(
  plugin: BubbleVaultPlugin,
  text: ActionText,
  title: string,
  task: TaskRef,
  date: DateAsk | null,
): Promise<Answer | null> {
  return new Promise((resolve) =>
    new ReasonModal(
      plugin.app,
      plugin,
      text,
      title,
      task,
      date,
      resolve,
    ).open(),
  );
}

/**
 * Run an action on a task with `el` marked busy; `why` first asks the
 * reason (and a date when asked), which goes into the bubble the core
 * writes for the change, with any pasted screenshot.
 */
export function runner(
  plugin: BubbleVaultPlugin,
  el: HTMLElement,
  task: TaskRef,
  text: ActionText,
): { busy: Busy; why: Why } {
  const path = task.file.path;
  const busy: Busy = (run) => {
    el.addClass("is-busy");
    void run()
      .catch((error) => logError("tasks.cockpit", error, path))
      .finally(() => el.removeClass("is-busy"));
  };
  const why: Why = (title, run, date) => () =>
    busy(async () => {
      const answer = await ask(plugin, text, title, task, date ?? null);
      if (!answer) return;
      // The task actions return true once the note is written; a
      // failure shows its own notice.
      if ((await run(answer.reason, answer.date)) === true)
        new Notice(text.saved(title, task.title));
    });
  return { busy, why };
}

/**
 * Set the start state, and plan the task for today when it has no plan
 * date yet; true when the status was written.
 */
export async function startTask(
  plugin: BubbleVaultPlugin,
  task: TaskRef,
  state: string,
  reason: string,
): Promise<boolean> {
  const path = task.file.path;
  const done = await plugin.taskStatus(state, reason, path);
  if (done && !task.plan) await plugin.taskDate("today", undefined, path, "");
  return done;
}

/**
 * Copy the task's AI prompt, with absolute paths, to the clipboard. With
 * `start`, a task not yet in that state moves to it with a bubble that
 * says AI picked it up. An open task whose plan date has passed or is
 * empty is planned for today.
 */
export async function copyTaskPrompt(
  plugin: BubbleVaultPlugin,
  task: TaskRef,
  text: ActionText,
  start: string | null,
): Promise<void> {
  const profile = await plugin.profile();
  if (!profile) return;
  try {
    const prompt = core.taskPrompt(
      profile.toml,
      vaultBase(plugin.app) ?? "",
      task.file.path,
      task.owner ?? "",
      todayText(),
    );
    await navigator.clipboard.writeText(prompt);
    const path = task.file.path;
    const done = start
      ? await plugin.taskStatus(start, text.taskPromptReason, path)
      : false;
    // The row may be stale: decide on the plan date the note has now.
    const plan = dayOf(
      core.taskInfo(profile.toml, await plugin.app.vault.read(task.file)).plan,
    );
    const moved =
      !task.closed && (!start || done) && (!plan || plan < todayText())
        ? await plugin.taskDate("today", undefined, path, "")
        : false;
    new Notice(
      done
        ? text.saved(text.taskPromptStarted, task.title)
        : moved
          ? text.saved(text.taskPromptToday, task.title)
          : text.taskPromptCopied,
    );
  } catch (error) {
    void logError("tasks.cockpit", error, task.file.path);
  }
}

/**
 * The task menu: `plan` holds the plan and deadline items, `more` the
 * status, assign or move and open items, `all` both (a right click),
 * `status` the states only.
 */
export function taskMenu(
  plugin: BubbleVaultPlugin,
  event: MouseEvent,
  task: TaskRef,
  text: ActionText,
  why: Why,
  busy: Busy,
  today: string,
  part: "plan" | "more" | "all" | "status",
  /** The row's details, for a row that has them. */
  details?: { open: boolean; toggle: () => void },
  /** The state Start sets, for a plan menu that offers Start on top; null for none. */
  start: string | null = null,
): void {
  const path = task.file.path;
  const menu = new Menu();
  void plugin.profile().then((profile) => {
    if (!profile) return;
    const add = (
      section: string,
      title: string,
      icon: string,
      click: (evt: MouseEvent | KeyboardEvent) => void,
    ) =>
      menu.addItem((item) =>
        item.setTitle(title).setIcon(icon).setSection(section).onClick(click),
      );
    // The row's ⋯ leaves out the status and the dossier: they have buttons of their own.
    if (part === "status" || part === "all")
      for (const s of profile.info.taskStates) {
        menu.addItem((item) =>
          item
            .setTitle(s.label)
            .setSection("status")
            .setChecked(s.id === task.state)
            .onClick(why(s.label, (r) => plugin.taskStatus(s.id, r, path))),
        );
      }
    if (start && (part === "plan" || part === "all"))
      add(
        "start",
        text.start,
        "play",
        why(text.start, (r) => startTask(plugin, task, start, r)),
      );
    if (part === "plan" || part === "all") {
      const shift = (label: string, icon: string, to: Shift) =>
        add(
          "plan",
          label,
          icon,
          why(label, (r) => plugin.taskShift(to, path, r)),
        );
      const workdays = profile.info.workdays;
      if (task.plan !== today) shift(text.planToday, "sun", "today");
      shift(text.planDays(1, workdays), "calendar-plus", "tomorrow");
      shift(text.planDays(3, workdays), "calendar-plus-2", "+3");
      shift(text.planWeekend, "sofa", "weekend");
      shift(text.menuMonday, "calendar-arrow-up", "next-monday");
      shift(text.planWeek, "calendar-range", "next-week");
      add(
        "plan",
        text.menuPlan,
        "calendar",
        why(text.menuPlan, (r, d) => plugin.taskDate("plan", d, path, r), {
          label: text.plan,
          current: task.plan || today,
        }),
      );
      if (task.plan)
        add(
          "plan",
          text.menuClearPlan,
          "calendar-x",
          why(text.menuClearPlan, (r) => plugin.taskDate("plan", "", path, r)),
        );
      add(
        "deadline",
        text.menuDeadline,
        "flag",
        why(
          text.menuDeadline,
          (r, d) => plugin.taskDate("deadline", d, path, r),
          {
            label: text.deadline,
            current: task.deadline,
          },
        ),
      );
    }
    if (part === "all")
      // An inbox task is assigned; one with a dossier moves to another.
      add(
        "note",
        task.owner ? text.menuMove : text.menuAssign,
        "folder-input",
        () => busy(() => plugin.toOwner(!task.owner, undefined, path)),
      );
    if (part === "more" || part === "all") {
      // A calendar chip has no row to open.
      if (details)
        add(
          "note",
          details.open ? text.menuHideDetails : text.menuDetails,
          "chevrons-up-down",
          details.toggle,
        );
      add(
        "note",
        text.menuOpen,
        "file-plus",
        () => void plugin.app.workspace.getLeaf("tab").openFile(task.file),
      );
    }
    menu.showAtMouseEvent(event);
  });
}

/**
 * The small popup every task action opens: a required reason, pasted
 * screenshots (saved as attachments next to the task, embedded below the
 * reason) and, for a date action, the date.
 */
class ReasonModal extends Modal {
  private shots: Shots | null = null;
  private settled = false;

  constructor(
    app: App,
    private readonly plugin: BubbleVaultPlugin,
    private readonly text: ActionText,
    private readonly title: string,
    /** The task the action and the screenshots belong to. */
    private readonly task: TaskRef,
    private readonly date: DateAsk | null,
    private readonly resolve: (answer: Answer | null) => void,
  ) {
    super(app);
  }

  onOpen(): void {
    this.titleEl.setText(this.title);
    // Which task this is for: the popup covers the cockpit.
    const about = this.contentEl.createDiv({ cls: "bv-ck-reason-task" });
    about.createDiv({ cls: "bv-ck-reason-title", text: this.task.title });
    about.createDiv({
      cls: "bv-ck-reason-meta",
      text: [this.task.dossier || this.text.inbox, this.task.status]
        .filter(Boolean)
        .join(" · "),
    });
    this.modalEl.addClass("bv-modal", "bv-ck-reason");
    let day = this.date?.current ?? "";
    if (this.date) {
      new Setting(this.contentEl).setName(this.date.label).addText((t) => {
        t.inputEl.type = "date";
        t.setValue(day).onChange((v) => (day = v));
      });
    }
    const area = this.contentEl.createEl("textarea", {
      cls: "bv-input",
      attr: { placeholder: this.text.reasonHint, rows: "3" },
    });
    this.shots = pasteShots(area, this.contentEl, this.text.reasonRemove);
    const submit = () => void this.submit(area.value, day);
    area.addEventListener("keydown", submitOnEnter(submit));
    new Setting(this.contentEl)
      .addButton((b) =>
        b.setButtonText(this.text.modalCancel).onClick(() => this.close()),
      )
      .addButton((b) =>
        b.setButtonText(this.text.reasonSave).setCta().onClick(submit),
      );
    window.setTimeout(() => area.focus(), 0);
  }

  private async submit(typed: string, day: string): Promise<void> {
    const reason = typed.trim();
    if (!reason || (this.date && !day)) return;
    this.settled = true;
    const images = this.shots?.take() ?? [];
    this.close();
    let embeds: string[];
    try {
      embeds = await this.plugin.saveImages(images, this.task.file.path);
    } catch (error) {
      // Without its screenshot the reason would be incomplete: change nothing.
      void logError("tasks.cockpit", error, this.task.file.path);
      new Notice(this.text.reasonImageFailed);
      this.resolve(null);
      return;
    }
    this.resolve({ reason: [reason, ...embeds].join("\n\n"), date: day });
  }

  onClose(): void {
    this.shots?.discard();
    this.contentEl.empty();
    if (!this.settled) this.resolve(null);
  }
}

/** The title of the wiki `owner`, "" for none. */
export function ownerTitle(app: App, owner: string | null): string {
  if (!owner) return "";
  const slug = owner.replace(/\.md$/, "").split("/").pop() ?? "";
  const file = app.vault.getFileByPath(owner);
  return file ? noteTitle(app.metadataCache.getFileCache(file), slug) : slug;
}

/** The task in `file`, as the shared actions need it, from what the core read. */
export function taskRef(
  app: App,
  states: { id: string; closed: boolean }[],
  file: TFile,
  info: TaskInfo,
  owner: string | null,
): TaskRef {
  return {
    file,
    title: noteTitle(app.metadataCache.getFileCache(file), file.basename),
    status: info.status ?? "",
    state: info.state,
    closed: states.find((s) => s.id === info.state)?.closed ?? false,
    plan: dayOf(info.plan),
    deadline: dayOf(info.deadline),
    owner,
    dossier: ownerTitle(app, owner),
  };
}

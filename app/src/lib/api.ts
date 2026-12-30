import { invoke } from "@tauri-apps/api/core";

export type Area = "work" | "personal" | "global";
export type Kind = "rules" | "note" | "handoff" | "memory" | "session" | "doc" | "commit" | "todo";
export type Doc = { id: number; path: string; area: Area; project: string; kind: Kind; title: string; date: string; size: number };
export type Project = { area: Area; name: string; path: string; stack: string[]; branch: string; last_commit: string; last_commit_date: string; counts: Partial<Record<Kind, number>> };
export type Overview = { projects: Project[]; shared: Doc[]; folders: string[] };
export type Hit = Doc & { snippet: string };
/** `next` is where the next part of a long session starts. */
export type Page = { doc: Doc; text: string; editable: boolean; next: number | null };
export type Saved = { id: number; masked: number };
export type AiSettings = { ai_personal: boolean; ai_work: boolean; monthly_cap_usd: number; model: string; fallback: string };
export type AiState = { settings: AiSettings; has_key: boolean; spent: number };
export type Source = { n: number; id: number; title: string; area: Area; project: string; kind: Kind; date: string };
export type Answer = { text: string; sources: Source[]; cost: number };

export type Sizes = Record<string, number>;
export type StorageOverview = {
  now: { at: number; total: number; free: number; kinds: Sizes; places: Sizes } | null;
  grown: { since: number; used: number; kinds: Sizes; places: [string, number][] } | null;
};
export type Item = { id: string; group: "downloads" | "builds" | "docker" | "temp" | "agents" | "apps"; name: string; detail: string; bytes: number; pick: boolean; blocked: string | null };
export type Cleanable = { items: Item[]; volumes: number; docker: boolean };
export type Part = { path: string; bytes: number };
export type MacApp = { id: string; name: string; path: string; bytes: number; data: Part[]; data_bytes: number; used: string | null; running: boolean; note: string | null; removable: boolean };
export type Leftover = { id: string; detail: string; parts: Part[]; bytes: number };
export type Apps = { apps: MacApp[]; leftovers: Leftover[]; full_access: boolean };
export type Done = { freed: number; failed: string[] };

async function call<T>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  // Sample data, so the interface can be opened in a normal browser while developing.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) return (await import("./mock")).mock(name, args) as T;
  return invoke<T>(name, args);
}

export const api = {
  overview: () => call<Overview>("overview"),
  uncommitted: (area: Area, name: string) => call<number>("uncommitted", { area, name }),
  /** Up to 200 at a time, newest first. */
  docs: (area: Area, project: string, kind: Kind, like: string, skip: number) => call<Doc[]>("docs", { area, project, kind, like, skip }),
  recent: (area: Area, project: string) => call<Doc[]>("recent", { area, project }),
  read: (id: number, from = 0) => call<Page>("read", { id, from }),
  find: (query: string, area: Area | null, project: string | null, kind: Kind | null) => call<Hit[]>("find", { query, area, project, kind }),
  create: (area: Area, project: string, kind: Kind, title: string, body: string) => call<Saved>("create", { area, project, kind, title, body }),
  save: (id: number, text: string) => call<Saved>("save", { id, text }),
  remove: (id: number) => call<void>("remove", { id }),
  reveal: (id: number) => call<void>("reveal", { id }),
  openFolder: (area: Area, name: string) => call<void>("open_folder", { area, name }),
  openLink: (url: string) => call<void>("open_link", { url }),
  aiState: () => call<AiState>("ai_state"),
  aiSettings: (settings: AiSettings) => call<AiState>("ai_settings", { settings }),
  aiKey: (value: string | null) => call<AiState>("ai_key", { value }),
  ask: (question: string, area: Area | null, project: string | null) => call<Answer>("ask", { question, area, project }),
  summarize: (id: number) => call<Answer>("summarize", { id }),
  tags: (area: Area, text: string) => call<string[]>("tags", { area, text }),
  storage: () => call<StorageOverview>("storage"),
  storageMeasure: () => call<StorageOverview>("storage_measure"),
  storageItems: () => call<Cleanable>("storage_items"),
  storageClean: (ids: string[]) => call<Done>("storage_clean", { ids }),
  storageApps: () => call<Apps>("storage_apps"),
  storageUninstall: (id: string, data: boolean) => call<Done>("storage_uninstall", { id, data }),
  storageLeftovers: (ids: string[]) => call<Done>("storage_leftovers", { ids }),
  storageOpen: (place: "trash" | "access") => call<void>("storage_open", { place }),
};

export const kindName: Record<Kind, string> = { rules: "Rules", note: "Note", handoff: "Handoff", memory: "Memory", session: "Session", doc: "Project doc", commit: "Commits", todo: "To-dos" };
/** Sizes the way Finder shows them. */
export const bytes = (n: number) => {
  const a = Math.abs(n);
  return a >= 1e9 ? `${(a / 1e9).toFixed(a < 1e11 ? 1 : 0)} GB` : a >= 1e6 ? `${Math.round(a / 1e6)} MB` : `${Math.max(1, Math.round(a / 1e3))} KB`;
};
export const message = (e: unknown) => {
  const s = String(e instanceof Error ? e.message : e);
  return s.charAt(0).toUpperCase() + s.slice(1);
};

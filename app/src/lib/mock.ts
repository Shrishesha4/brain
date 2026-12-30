// Sample data for opening the interface in a normal browser during development. Never shipped.
import type { AiState, Apps, Cleanable, Doc, Kind, Project, StorageOverview } from "./api";

const p = (area: "work" | "personal", name: string, stack: string[], branch: string, counts: Project["counts"]): Project => ({
  area, name, stack, branch, counts, path: `/Users/me/dev/${area}/${name}`, last_commit: "Keep the search box focused after clearing it", last_commit_date: "2026-12-27 19:01",
});
const projects = [
  p("work", "billing-api", ["Docker", "Go", "Svelte"], "main", { note: 4, memory: 6, session: 42, doc: 38, commit: 1, todo: 1 }),
  p("work", "admin", ["Next.js", "TypeScript"], "main", { note: 1, session: 9, doc: 12 }),
  p("personal", "tiny-shop", ["Next.js", "TypeScript"], "main", { note: 3, handoff: 2, session: 13, doc: 60, commit: 1 }),
  p("personal", "weather-cli", ["Rust"], "main", { note: 1, session: 5, doc: 7 }),
];
const d = (id: number, kind: Kind, title: string, date: string, project = "tiny-shop"): Doc => ({ id, kind, title, date, project, area: project ? "personal" : "global", path: `/Users/me/dev/.brain/${id}.md`, size: 1 });
const docs = [
  d(1, "handoff", "Checkout is half done", "2026-12-27 18:40"),
  d(2, "handoff", "Product search works, tests green", "2026-12-26 22:10"),
  d(3, "note", "Prices are stored in cents", "2026-12-27 12:00"),
  d(4, "note", "Why Redis stays optional", "2026-12-20 09:12"),
  d(5, "session", "Keep the cart after a reload", "2026-12-25"),
  d(6, "session", "Add a search box to the product list", "2026-12-24"),
  d(7, "doc", "docs/architecture.md", "2026-12-27 19:01"),
  d(8, "commit", "Recent commits", "2026-12-27 19:01"),
];
const shared = [d(20, "rules", "My rules for every agent", "2026-12-28 00:41", ""), d(21, "note", "About me", "2026-12-28 01:10", "")];
let state: AiState = { settings: { ai_personal: true, ai_work: false, monthly_cap_usd: 5, model: "~anthropic/claude-haiku-latest", fallback: "~openai/gpt-luna-latest" }, has_key: true, spent: 0.0412 };
const text = "# Checkout is half done\n\n## Goal\n\nLet people pay without making an account.\n\n## Done\n\n- Product pages read prices from `data/products.json`\n- The cart survives a reload\n\n## Left to do\n\n1. Shipping rules\n2. Re-run `npm test -- checkout`\n\n| Page | Score |\n|---|---|\n| Home | 98 |\n| Product | 94 |\n\n```ts\nconst total = items.reduce((a, i) => a + i.price * i.count, 0);\n```\n\n> Don't restart the live server without asking.\n";
const session = Array.from({ length: 45 }, (_, i) => `## user\n\nMake step ${i + 1} work, then show me.\n\n## assistant\n\nStep ${i + 1} works. I changed \`src/step${i + 1}.ts\` and ran its test.\n\n`).join("");

const G = 1e9;
const storage: StorageOverview = {
  now: { at: Date.now() / 1000, total: 494 * G, free: 291 * G, kinds: { apps: 31 * G, projects: 22.4 * G, caches: 19.8 * G, docker: 34.1 * G, tools: 8.2 * G, temp: 6.3 * G }, places: {} },
  grown: { since: Date.now() / 1000 - 7 * 86400, used: 14.2 * G, kinds: { apps: 0.4 * G, projects: 3.1 * G, caches: 2.2 * G, docker: 8.9 * G, tools: -0.6 * G }, places: [["Docker images and cache", 8.1 * G], ["personal/tiny-shop", 3 * G], ["npm downloads", 1.4 * G], ["Docker volumes", 0.8 * G]] },
};
const items: Cleanable = {
  docker: true, volumes: 2.4 * G,
  items: [
    { id: "docker-build-cache", group: "docker", name: "Docker build cache", detail: "The next image build takes longer", bytes: 12.6 * G, pick: true, blocked: null },
    { id: "cache:rust", group: "builds", name: "Rust build files", detail: "Every Rust project builds from scratch next time", bytes: 6.1 * G, pick: false, blocked: null },
    { id: "image:a", group: "docker", name: "node:20", detail: "Image no container uses, made 3 months ago", bytes: 1.6 * G, pick: false, blocked: null },
    { id: "cache:npm", group: "downloads", name: "npm downloads", detail: "Downloaded again when needed", bytes: 4.3 * G, pick: true, blocked: null },
    { id: "cache:homebrew", group: "downloads", name: "Homebrew downloads", detail: "Old installers. Homebrew downloads them again if needed", bytes: 1.9 * G, pick: true, blocked: null },
    { id: "build:1", group: "builds", name: "billing-api: installed packages", detail: "frontend/node_modules · used today", bytes: 1.2 * G, pick: false, blocked: "Something is running in billing-api" },
    { id: "build:2", group: "builds", name: "weather-cli: build files", detail: "target · quiet for 64 days", bytes: 0.8 * G, pick: true, blocked: null },
    { id: "temp:1", group: "temp", name: "Claude Code scratch files: tiny-shop", detail: "Untouched for 4 days", bytes: 2.6 * G, pick: true, blocked: null },
    { id: "temp:2", group: "temp", name: "Claude Code scratch files: billing-api", detail: "Untouched for 0 days", bytes: 3.1 * G, pick: false, blocked: "This session is still open" },
    { id: "temp:old", group: "temp", name: "154 smaller temporary items", detail: "Untouched for 3 days or more", bytes: 0.2 * G, pick: true, blocked: null },
    { id: "agent:versions:Claude Code", group: "agents", name: "Old Claude Code versions", detail: "Replaced by an update", bytes: 0.7 * G, pick: true, blocked: null },
    { id: "cache:agent-codex", group: "agents", name: "Codex's own Python and Node", detail: "A large download that Codex made for itself", bytes: 1.3 * G, pick: false, blocked: null },
    { id: "appcache:b", group: "apps", name: "Brave Browser cache", detail: "The app fills it again", bytes: 0.9 * G, pick: false, blocked: "Quit Brave Browser first" },
  ],
};
const app = (name: string, size: number, data: number, used: string | null, more = {}) => ({ id: name, name, path: `/Applications/${name}.app`, bytes: size * G, data: data ? [{ path: `/Users/me/Library/Application Support/${name}`, bytes: data * 0.9 * G }, { path: `/Users/me/Library/Caches/com.example.${name}`, bytes: data * 0.1 * G }] : [], data_bytes: data * G, used, running: false, note: null, removable: true, ...more });
const apps: Apps = {
  full_access: false,
  apps: [app("Xcode", 11.2, 6.4, "2026-08-02"), app("Brave Browser", 0.6, 2.8, "2026-12-28", { running: true }), app("OrbStack", 0.5, 0, "2026-12-28", { note: "Its data holds your Docker databases, so only the app itself can be removed here." }), app("Figma", 0.4, 0.3, "2026-10-11"), app("Zed", 0.2, 0.1, null), app("Brain", 0.01, 0.1, "2026-12-28", { removable: false, note: "This app. Its data is your notes index." })],
  leftovers: [{ id: "folder:Sketchy", detail: "No installed app has this name. Last changed 2026-09-14", bytes: 0.42 * G, parts: [{ path: "/Users/me/Library/Application Support/Sketchy", bytes: 0.42 * G }] }, { id: "startup:me.gone", detail: "Starts at login, but its program is gone: /Users/me/bin/agent", bytes: 4096, parts: [{ path: "/Users/me/Library/LaunchAgents/me.gone.plist", bytes: 4096 }] }, { id: "com.example.oldnotes", detail: "No installed app uses this name", bytes: 0.31 * G, parts: [{ path: "/Users/me/Library/Application Support/com.example.oldnotes", bytes: 0.31 * G }] }, { id: "cask:dictation", detail: "The app is gone, but Homebrew still lists it and could install it again on an upgrade", bytes: 12000, parts: [] }],
};

export async function mock(name: string, a: Record<string, unknown>): Promise<unknown> {
  await new Promise((r) => setTimeout(r, 60));
  const doc = [...docs, ...shared].find((x) => x.id === a.id) ?? (Number(a.id) >= 1000 ? docs[4]! : docs[0]!);
  switch (name) {
    case "overview": return { projects, shared, folders: ["~/dev/work", "~/dev/personal"] };
    case "uncommitted": return 2;
    case "recent": return docs;
    case "docs": {
      // Enough to try paging and filtering.
      const many = a.kind === "session" ? Array.from({ length: 450 }, (_, i) => d(1000 + i, "session", `Session number ${450 - i}`, "2026-12-20")) : docs.filter((x) => x.kind === a.kind);
      return many.filter((x) => x.title.toLowerCase().includes(String(a.like).toLowerCase())).slice(Number(a.skip), Number(a.skip) + 200);
    }
    case "read": return { doc, text: doc.kind === "session" ? session : text, editable: doc.kind !== "session" && doc.kind !== "doc", next: doc.kind === "session" && !a.from ? 5 : null };
    case "find": return docs.slice(0, 6).map((x) => ({ ...x, snippet: "…the \u0002cart\u0003 survives a reload, and <b>prices</b> come from a file…" }));
    case "ai_state": return state;
    case "ai_settings": return (state = { ...state, settings: a.settings as AiState["settings"] });
    case "ai_key": return (state = { ...state, has_key: !!a.value });
    case "ask": return { text: "Redis is **optional**: it only holds shared state when there is more than one server [1]. ClickHouse is required [2].", cost: 0.0009, sources: [{ n: 1, ...docs[3] }, { n: 2, ...docs[2] }] };
    case "summarize": return { text: "## Goal\n\nKeep the cart after a reload.\n", sources: [], cost: 0.004 };
    case "tags": return ["cart", "checkout", "tests"];
    case "create": case "save": return { id: 1, masked: 0 };
    case "storage": case "storage_measure": return storage;
    case "storage_items": return { ...items };
    case "storage_apps": return { ...apps };
    case "storage_clean": items.items = items.items.filter((i) => !(a.ids as string[]).includes(i.id)); return { freed: 18.9 * G, failed: [] };
    case "storage_uninstall": apps.apps = apps.apps.filter((x) => x.id !== a.id); return { freed: 0.7 * G, failed: [] };
    case "storage_leftovers": apps.leftovers = []; return { freed: 0.3 * G, failed: [] };
    default: return null;
  }
}

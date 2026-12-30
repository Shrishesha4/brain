import type { Area, Kind } from "./api";

export type Route =
  | { at: "home" }
  | { at: "project"; area: Area; name: string; tab?: Kind | "" }
  | { at: "doc"; id: number; edit?: boolean }
  | { at: "new"; area: Area; project: string; kind: Kind; title?: string; body?: string }
  | { at: "search" }
  | { at: "ask" }
  | { at: "storage" }
  | { at: "settings" };

class Nav {
  route = $state.raw<Route>({ at: "home" });
  past = $state.raw<Route[]>([]);
  // Kept while moving between pages, so going back to a search shows the same results.
  query = $state("");
  searchArea = $state<Area | null>(null);

  go(r: Route, replace = false) {
    if (!replace) this.past = [...this.past.slice(-40), this.route];
    this.route = r;
  }
  back() {
    const last = this.past.at(-1);
    if (!last) return;
    this.past = this.past.slice(0, -1);
    this.route = last;
  }
}

export const nav = new Nav();

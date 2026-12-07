import { hydratePage, type PageHandlers, renderPage } from "./pages.ts";
import { modelPath, parsePath, type Route, routeKey, routePath, sameRoute } from "./routes.ts";
import { HEAD_SELECTOR, headTags, pageMeta, simulatorMeta } from "./seo.ts";
import type { HidBlockerText } from "./support.ts";
import type { ViewContext } from "./view.ts";

/**
 * Moving between the site's pages in the browser. Each page has its own address and its own pre-rendered
 * HTML file (static-site.ts); once the app runs, a click on a link to another page of the same language
 * renders that page's view in place (pages.ts) and updates the address, title and metadata, so a device
 * that is open stays open. Links to the other language, to a simulator (`?demo=`), elsewhere, or clicked
 * with a modifier key load as usual.
 */

/** A plain left click, as opens a link in the same tab. */
export function isPlainClick(event: MouseEvent): boolean {
  return event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey;
}

export interface RouterOptions {
  readonly ctx: ViewContext;
  /** Where the page's view goes: `#page`. */
  readonly container: HTMLElement;
  /** What scrolls the view; back to its top on another page. */
  readonly scroller: HTMLElement;
  readonly blocker: HidBlockerText | null;
  readonly handlers: PageHandlers;
  /** The model of the simulator the page was opened with (`?demo=`), whose page is the one to list. */
  readonly simulatedModel: string | null;
  /** The title while something covers the page (an open device), else `null` for the page's own. */
  titleOverride(): string | null;
  /** After the address changed. */
  onNavigate(): void;
}

export interface Router {
  /** The page at the current address. */
  readonly route: Route;
  /** Writes the page's title and metadata again, as after a device opened or closed. */
  applyHead(): void;
}

/**
 * Shows the page at the current address: a pre-rendered view that matches it (`data-route`) is wired up as
 * it is; otherwise (the dev server, 404.html in another language) it is rendered first. Then follows links.
 */
export function startRouter(options: RouterOptions): Router {
  const { ctx, container, scroller, blocker, handlers } = options;
  const { site, lang } = ctx;
  let route = parsePath(site, location.pathname).route;

  // A simulator's address (`?demo=`) is not to be listed; its model's page is.
  const applyHead = () => {
    const meta = pageMeta(ctx, route);
    const demo = new URLSearchParams(location.search).has("demo");
    const simulated = options.simulatedModel;
    const shown = demo ? simulatorMeta(meta, simulated ? modelPath(site, simulated, lang) : null) : meta;
    document.title = options.titleOverride() ?? shown.title;
    for (const node of document.head.querySelectorAll(HEAD_SELECTOR)) node.remove();
    document.head.insertAdjacentHTML("beforeend", headTags(shown, { verification: false }).html);
  };

  const show = (next: Route, { focus }: { focus: boolean }) => {
    route = next;
    container.innerHTML = renderPage(ctx, route).html;
    container.dataset.route = routeKey(route, lang);
    hydratePage(container, route, ctx, blocker, handlers);
    applyHead();
    options.onNavigate();
    scroller.scrollTop = 0;
    // Like a page load for assistive tech: the new page's heading takes focus.
    if (focus && !container.hidden) container.querySelector<HTMLElement>("h1")?.focus({ preventScroll: true });
  };

  // The address of a page is written with a trailing slash; one typed without is put right.
  if (route.kind !== "notFound") {
    const path = routePath(route, lang);
    if (location.pathname !== path) history.replaceState(history.state, "", path + location.search + location.hash);
  }
  if (container.dataset.route === routeKey(route, lang)) {
    hydratePage(container, route, ctx, blocker, handlers);
    applyHead();
  } else {
    show(route, { focus: false });
  }

  document.addEventListener("click", (event) => {
    if (event.defaultPrevented || !isPlainClick(event) || !(event.target instanceof Element)) return;
    const link = event.target.closest<HTMLAnchorElement>("a[href]");
    if (!link || (link.target && link.target !== "_self") || link.hasAttribute("download")) return;
    const url = new URL(link.href);
    if (url.origin !== location.origin || url.search !== "") return;
    const to = parsePath(site, url.pathname);
    if (to.lang !== lang || to.route.kind === "notFound") return;
    event.preventDefault();
    const path = routePath(to.route, lang);
    if (path === location.pathname && location.search === "" && sameRoute(to.route, route)) return;
    history.pushState(null, "", path);
    show(to.route, { focus: true });
  });

  addEventListener("popstate", () => {
    const to = parsePath(site, location.pathname);
    if (to.lang !== lang) {
      location.reload();
      return;
    }
    if (!sameRoute(to.route, route)) show(to.route, { focus: true });
  });

  return {
    get route() {
      return route;
    },
    applyHead,
  };
}

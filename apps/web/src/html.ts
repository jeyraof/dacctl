/**
 * Markup built as strings, for the views that are pre-rendered at build time (scripts/prerender.ts) and
 * rendered again in the browser (router.ts) by the same functions. Text and attribute values are escaped;
 * only `Html` values (from `html` and `raw`) go in as markup.
 */

/** Markup that is safe to insert as it is. */
export class Html {
  readonly html: string;

  constructor(html: string) {
    this.html = html;
  }

  toString(): string {
    return this.html;
  }
}

/** What a template takes: markup, text (escaped), or nothing (`null`, `undefined`, `false`), or a list of them. */
export type Child = Html | string | number | null | undefined | false | readonly Child[];

const ESCAPES: Readonly<Record<string, string>> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };

/** Text as markup: `&`, `<`, `>` and quotes escaped, so it can go between tags or in a quoted attribute. */
export function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => ESCAPES[c]);
}

/** Trusted markup, inserted as it is. */
export function raw(markup: string): Html {
  return new Html(markup);
}

function render(child: Child): string {
  if (child === null || child === undefined || child === false) return "";
  if (child instanceof Html) return child.html;
  if (Array.isArray(child)) return child.map(render).join("");
  return escapeHtml(String(child));
}

/**
 * A template of markup: the literal parts are markup, the values are escaped unless they are `Html`.
 * Values inside attributes must be quoted in the template (`href="${url}"`).
 */
export function html(strings: TemplateStringsArray, ...values: readonly Child[]): Html {
  let out = strings[0];
  values.forEach((value, i) => {
    out += render(value) + strings[i + 1];
  });
  return new Html(out);
}

/** Children joined into one piece of markup. */
export function join(children: readonly Child[], separator: Child = ""): Html {
  return new Html(children.map(render).join(render(separator)));
}

/** Attribute values by name. `true` gives a bare attribute; `false`, `null` and `undefined` leave it out. */
export type Attrs = Readonly<Record<string, string | number | boolean | null | undefined>>;

/** Attributes as markup, each with a leading space: ` class="a" hidden`. */
export function attrs(values: Attrs): Html {
  let out = "";
  for (const [name, value] of Object.entries(values)) {
    if (value === false || value === null || value === undefined) continue;
    out += value === true ? ` ${name}` : ` ${name}="${escapeHtml(String(value))}"`;
  }
  return new Html(out);
}

/** An element: `tag` with `attributes` and `children`. Void elements (`img`, `input`, …) take no children. */
export function h(tag: string, attributes: Attrs = {}, ...children: Child[]): Html {
  const open = `<${tag}${attrs(attributes).html}>`;
  return VOID.has(tag) ? new Html(open) : new Html(`${open}${render(children)}</${tag}>`);
}

const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);

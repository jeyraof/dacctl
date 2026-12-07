/**
 * The public site's settings in one place: where it lives, and the search engines' ownership tokens.
 * Read by the page metadata (seo.ts), which the build writes into every page (scripts/prerender.ts).
 */

/** The site's address, without a trailing slash. Canonical links, the sitemap and og:image are absolute on it. */
export const SITE_ORIGIN = "https://dac.leejaeyoung.org";

export const SITE_NAME = "DACctl";

/** The source code, linked from the pages. */
export const SOURCE_URL = "https://github.com/jeyraof/dacctl";

/** A new GitHub issue from the device report form, with the model filled in if given. */
export function reportUrl(modelId?: string): string {
  const query = new URLSearchParams({ template: "device-report.yml", ...(modelId ? { model: modelId } : {}) });
  return `${SOURCE_URL}/issues/new?${query}`;
}

/**
 * Site-verification tokens of the search engines' webmaster tools: paste the `content` value each one
 * gives for its meta tag. Every page then carries that tag; an empty token adds none.
 * - `google`: Google Search Console, `<meta name="google-site-verification">`
 * - `naver`: Naver Search Advisor (네이버 서치어드바이저), `<meta name="naver-site-verification">`
 * - `bing`: Bing Webmaster Tools, `<meta name="msvalidate.01">`
 */
export const SITE_VERIFICATION: Readonly<Record<"google" | "naver" | "bing", string>> = {
  google: "",
  naver: "",
  bing: "",
};

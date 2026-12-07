import type { Lang } from "./prefs.ts";
import type { Brand } from "./routes.ts";

/**
 * What the pages say about a brand beyond the core's data, by brand id (the first half of its model ids).
 * A brand missing here is shown by its name alone, without an official app.
 */
export interface BrandInfo {
  /**
   * How Korean shops and buyers write the brand, shown after its name on the Korean pages ("FiiO(피오)").
   * Left out where they keep the Latin name.
   */
  readonly ko?: string;
  /** Other Korean spellings in use, listed once on the Korean brand page ("국내 표기"). */
  readonly koAlso?: readonly string[];
  /** The maker's own control app for these devices, named on its pages as what DACctl is an alternative to. */
  readonly officialApp?: Readonly<Record<Lang, string>>;
}

/*
 * Korean spellings, checked 2026-12-07 in Korean shop listings and communities (Danawa, importers' shops,
 * 0db, DCinside):
 * - FiiO 피오: schezade.co.kr (FiiO's Korean distributor), plan.danawa.com brand page.
 * - iBasso 아이바쏘: Danawa's brand filter; 아이바소 is rarer.
 * - NiceHCK: written in Latin letters; 나이스헥 in some listings, 나헥 as a nickname.
 * - TOPPING 토핑: an authorised dealer's listing (grooziq.com), compuzone.co.kr.
 * - JCally: mostly Latin; 제이캘리 where transliterated (Danawa, e-himart).
 * - TANCHJIM 탠치짐: schezade.co.kr, 0db reviews; 텐치짐 and 탄치짐 are also common.
 * - MOONDROP 수월우 (the Korean reading of 水月雨): Danawa listings, namu.wiki; 문드롭 is secondary.
 * - Fosi Audio 포시오디오: 11st (its importer's listing), schezade.co.kr.
 * - SHANLING 샨링: schezade.co.kr, 0db.
 *
 * Official apps, as the protocol documents name them (docs/protocols/<brand>/), only for brands DACctl
 * supports models of: the pages call DACctl an alternative to them.
 */
export const BRAND_INFO: Readonly<Record<string, BrandInfo>> = {
  ibasso: { ko: "아이바쏘", koAlso: ["아이바소"], officialApp: { en: "the iBasso UAC web app", ko: "iBasso UAC 웹앱" } },
  nicehck: { koAlso: ["나이스헥"], officialApp: { en: "the NiceHCK web tool", ko: "NiceHCK 웹 도구" } },
  fiio: { ko: "피오", officialApp: { en: "FiiO Control", ko: "FiiO Control" } },
  topping: { ko: "토핑", officialApp: { en: "the TOPPING Home web app", ko: "TOPPING Home 웹앱" } },
  jcally: { ko: "제이캘리" },
  tanchjim: { ko: "탠치짐", koAlso: ["텐치짐", "탄치짐"], officialApp: { en: "its Android app", ko: "Android 앱" } },
  moondrop: { ko: "수월우", koAlso: ["문드롭"], officialApp: { en: "MOONDROP HUB", ko: "MOONDROP HUB" } },
  fosi: { ko: "포시오디오", officialApp: { en: "Fosi Audio Control Center", ko: "Fosi Audio Control Center" } },
  shanling: { ko: "샨링", officialApp: { en: "Eddict Player for Android", ko: "Android용 Eddict Player" } },
};

export function brandInfo(brandId: string): BrandInfo {
  return BRAND_INFO[brandId] ?? {};
}

/** The brand's name for running text in `lang`: on Korean pages with its Korean name after it, "FiiO(피오)". */
export function brandName(brand: Pick<Brand, "id" | "name">, lang: Lang): string {
  const ko = brandInfo(brand.id).ko;
  return lang === "ko" && ko ? `${brand.name}(${ko})` : brand.name;
}

/** Every Korean spelling of the brand, the usual one first. */
export function koreanSpellings(brandId: string): string[] {
  const { ko, koAlso = [] } = brandInfo(brandId);
  return [...(ko ? [ko] : []), ...koAlso];
}

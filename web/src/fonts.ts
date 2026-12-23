/**
 * The faces the engine is given once a page draws text Inter has no glyph for (its `wantsFonts`):
 * Chinese and Japanese, then Korean, which the first lacks. Inter itself is in the engine. The files
 * are copied by scripts/build-engine.sh; the headless kit has the same two built in.
 */
export const LAZY_FONTS = ['DroidSansFallbackFull.ttf', 'NanumGothic-Regular.ttf']

/** Their addresses, whole ones: the engine's worker fetches them. */
export const lazyFonts = () => LAZY_FONTS.map((file) => new URL(`./fonts/${file}`, document.baseURI).href)

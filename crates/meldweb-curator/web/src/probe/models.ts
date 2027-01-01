/**
 * Delver X's three model tiers, which Gitaxian Probe boots alike
 * (crates/gitaxian-probe/engine/README.md, *Scope*). The download is each
 * tier's packed weights, on top of the ~19 MB engine and catalogue every tier
 * shares.
 */
export const MODELS = [
  { id: "alpha", label: "Alpha", download: "23 MB" },
  { id: "lambda", label: "Lambda", download: "28 MB" },
  { id: "gamma", label: "Gamma", download: "40 MB" },
] as const;

export type Model = (typeof MODELS)[number]["id"];

/**
 * Alpha until another is picked: it is the smallest download, and on the
 * probe's six fixture cards every tier names the card and its art 6/6 (the
 * engine README, *Accuracy and cost, measured*). Lambda lands on more exact
 * printings on 2.25 (5/6 against 2/6), but among same-art reprints that is
 * the catalogue's order, not the model's eye.
 */
export const DEFAULT_MODEL: Model = "alpha";

const KEY = "meldweb.scan-model";

/** The model last picked in this browser, for the deck's scan and the collection's alike. */
export function loadModel(
  storage: Pick<Storage, "getItem"> | undefined = globalThis.localStorage,
): Model {
  try {
    const saved = storage?.getItem(KEY);
    return MODELS.find((m) => m.id === saved)?.id ?? DEFAULT_MODEL;
  } catch {
    return DEFAULT_MODEL;
  }
}

export function saveModel(
  model: Model,
  storage: Pick<Storage, "setItem"> | undefined = globalThis.localStorage,
): void {
  try {
    storage?.setItem(KEY, model);
  } catch {
    // blocked storage: the pick lasts as long as the page
  }
}

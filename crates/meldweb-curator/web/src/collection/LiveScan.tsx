import { type ReactNode, useEffect, useRef, useState } from "react";
import { isTyping } from "../card/hotkeys";
import type { Place } from "../collection";
import type { Finish, NewCard } from "../deck";
import { formatPrice, type PriceBook, unitPrice } from "../prices";
import { beep } from "../probe/beep";
import {
  type HashBoot,
  type HashPick,
  type HashPrinting,
  hashAvailable,
  useHashReader,
} from "../probe/hash";
import { ModelPicker, useModel } from "../probe/ModelPicker";
import { printingsById } from "../probe/printings";
import {
  type Boot,
  frameOf,
  type Seen,
  useScanner,
  watch,
} from "../probe/scanner";
import { createTracker, type Speed, TRACKING } from "../probe/tracker";
import type { Currency } from "../scryfall";
import type { ScannedCopy } from "./scanned";
import {
  loadScanSettings,
  type ScanSettings,
  saveScanSettings,
} from "./scanSettings";
import { UNSORTED } from "./sections";
import "../card/card.css";
import "../probe/probe.css";
import { Waiting } from "../ui/Spinner";

/**
 * The least pause between one frame's scan ending and the next frame's being
 * taken. The pause is never shorter than the scan took, so the engine runs at
 * most half the time: a fixed pause had a phone, whose frames are slower,
 * scanning nearly flat out and lagging.
 */
const GAP_MS = 150;
/**
 * The hash reader's frames pause as long as they took too, with a floor of
 * its own, and back off to `IDLE_GAP_MS` once `IDLE_FRAMES` in a row held
 * nothing card-shaped: a phone left looking at an empty table should not run
 * hot.
 */
const HASH_GAP_MS = 50;
const IDLE_GAP_MS = 400;
const IDLE_FRAMES = 20;
/** Delver reads a frame the hash reader is unsure of at most this often. */
const DELVER_EVERY_MS = 1000;

/** A card the tracker took, and what the reader that read it says of its printing. */
type Reading =
  | { by: "hash"; name: string; pick: HashPick }
  | { by: "delver"; seen: Seen };

/** A card the session counted, newest first in the log. */
interface Entry {
  id: number;
  name: string;
  /** Null while its printing is looked up, before it goes in. */
  copy: ScannedCopy | null;
  image: string | null;
  /** Why it is not in the collection, when it is not. */
  refused: string | null;
  /**
   * The printings the hash reader could not tell apart, when it went in by
   * name for want of one: the user picks.
   */
  choices: HashPrinting[] | null;
  note: string | null;
  takenBack: boolean;
}

/** What the camera sees now: each card in view, and whether it is counted. */
interface InView {
  names: { name: string; counted: boolean }[];
  /** Card-shaped but not read yet: the hash reader was unsure. */
  unsure: boolean;
  took: number;
  by: "hash" | "delver";
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/**
 * Scanning cards into the collection, one after another: the camera is read a
 * frame at a time, and each card that holds still under it goes in once,
 * with a beep. The same card goes in again only after it has left the frame,
 * so a card left lying there is one copy (../probe/tracker.ts), and Same
 * again adds another for a stack of one card. Each copy is logged with a
 * Take back, since the printing is the scanner's guess.
 *
 * Two readers (ADR-0044): the hash reader on every frame, and Delver only on
 * the frames it is unsure of, booted the first time one comes. A printing the
 * hash reader cannot tell from its same-art reprints goes in by name, with
 * the candidates to pick from, rather than as a guess; the set of the last
 * printing counted settles the next card's, since a stack is usually one set.
 *
 * `onAdd`, `onTakeBack` and `onMove` apply to the collection as it is when called and
 * return a refusal, or null.
 */
export function LiveScan({
  places,
  prices,
  currency,
  onAdd,
  onTakeBack,
  onMove,
  onClose,
}: {
  places: readonly Place[];
  /**
   * The collection's prices, which pick a scanned card up once it is in, so
   * the log prices each copy without a lookup of its own.
   */
  prices: PriceBook;
  currency: Currency;
  onAdd: (copy: ScannedCopy) => string | null;
  onTakeBack: (copy: ScannedCopy) => string | null;
  onMove: (copy: ScannedCopy, to: string | null) => string | null;
  onClose: () => void;
}) {
  const [model, setModel] = useModel();
  const hash = useHashReader();
  const [delverWanted, setDelverWanted] = useState(!hashAvailable);
  useEffect(() => {
    if (hash.phase === "failed") setDelverWanted(true);
  }, [hash.phase]);
  const boot = useScanner(model, delverWanted);
  const video = useRef<HTMLVideoElement>(null);
  const [camera, setCamera] = useState<MediaStream | null>(null);
  const [audio, setAudio] = useState<AudioContext | null>(null);
  const [running, setRunning] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [inView, setInView] = useState<InView | null>(null);
  const [log, setLog] = useState<Entry[]>([]);
  // Open until scanning starts, so on a phone the camera and the log are what
  // fills the screen while cards go in.
  const [settingsOpen, setSettingsOpen] = useState(true);

  const nextId = useRef(0);

  const [prefs, setPrefs] = useState(() =>
    loadScanSettings(places.map((p) => p.name)),
  );
  const set = (change: Partial<ScanSettings>) =>
    setPrefs((p) => {
      const next = { ...p, ...change };
      saveScanSettings(next);
      return next;
    });
  const { at, finish, keepPrinting, sound, speed } = prefs;
  // The loop reads these as they are when a card is taken, rather than
  // restarting, and forgetting what it holds, whenever one changes.
  const settings = useRef({ ...prefs, audio, onAdd });
  settings.current = { ...prefs, audio, onAdd };

  useEffect(() => {
    if (video.current) video.current.srcObject = camera;
    return () => {
      for (const t of camera?.getTracks() ?? []) t.stop();
    };
  }, [camera]);

  useEffect(() => () => void audio?.close(), [audio]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const scanner = boot.phase === "ready" ? boot.scanner : null;
  const reader = hash.phase === "ready" ? hash.reader : null;
  // The loop reads whichever readers are up as it goes, so Delver booting
  // mid-scan does not restart it, and forget the card it holds.
  const readers = useRef({ scanner, reader });
  readers.current = { scanner, reader };
  const canRead = scanner !== null || reader !== null;
  /** The set of the last printing counted: see the comment above LiveScan. */
  const remembered = useRef<string | null>(null);

  useEffect(() => {
    if (!running || !canRead || !camera) return;
    let stopped = false;
    const tracker = createTracker(TRACKING[settings.current.speed]);

    const update = (id: number, change: Partial<Entry>) =>
      setLog((l) => l.map((e) => (e.id === id ? { ...e, ...change } : e)));

    /**
     * Logs and beeps for a card the tracker took as soon as it is taken, then
     * puts it into the collection once its printing is known.
     */
    const take = async (reading: Reading) => {
      const s = settings.current;
      if (s.sound && s.audio) beep(s.audio);
      const name =
        reading.by === "hash" ? reading.name : reading.seen.card.name;
      nextId.current += 1;
      const id = nextId.current;
      setLog((l) => [
        {
          id,
          name,
          copy: null,
          image: null,
          refused: null,
          choices: null,
          note: null,
          takenBack: false,
        },
        ...l,
      ]);
      let card: NewCard = { kind: "name", name };
      let image: string | null = null;
      let note: string | null = null;
      let choices: HashPrinting[] | null = null;
      const scryfallId =
        reading.by === "delver" ? reading.seen.card.scryfall_id : null;
      if (reading.by === "hash") {
        const { pick } = reading;
        if (!s.keepPrinting) {
          // by name, as asked
        } else if (pick.kind === "one") {
          const p = pick.printing;
          // The hash reader knows the set and number itself, so Scryfall is
          // asked only for the picture.
          card = { kind: "printing", set: p.set, num: p.number, name };
          image = await printingsById([p.scryfall_id]).then(
            (m) => m.get(p.scryfall_id)?.image ?? null,
            () => null,
          );
        } else {
          choices = pick.printings;
          note = `printing? ${pick.printings.length} share this art`;
        }
      } else if (s.keepPrinting && scryfallId) {
        try {
          const p = (await printingsById([scryfallId])).get(scryfallId);
          if (p) {
            card = { kind: "printing", set: p.set, num: p.num, name: p.name };
            image = p.image;
          } else note = "Scryfall has no printing for it, so by name";
        } catch (e) {
          note = `Scryfall could not name the printing (${message(e)}), so by name`;
        }
      } else if (s.keepPrinting) note = "no printing scanned, so by name";
      // Where it goes is decided when it was taken, not when Scryfall answered.
      const copy: ScannedCopy = { card, at: s.at, finish: s.finish };
      const refused = settings.current.onAdd(copy);
      if (refused && s.sound && s.audio) beep(s.audio, 220, 250);
      if (!refused && card.kind === "printing") remembered.current = card.set;
      update(id, { copy, image, note, refused, choices });
    };

    void (async () => {
      // A new feed each time scanning starts, so a card either reader tracked
      // before a pause is not carried into it.
      readers.current.reader?.forget();
      let delverFirst = true;
      let lastDelver = Number.NEGATIVE_INFINITY;
      let idle = 0;
      while (!stopped) {
        const v = video.current;
        if (document.hidden || !v?.videoWidth) {
          await sleep(250);
          continue;
        }
        const { reader, scanner } = readers.current;
        const grab = () => frameOf(v, v.videoWidth, v.videoHeight, false);
        const t0 = performance.now();
        // Null when the frame settles nothing either way: a card-shaped thing
        // neither reader read, which must not count as the card gone.
        let names: string[] | null = null;
        let unsure = false;
        let by: "hash" | "delver" = "delver";
        const readings = new Map<string, Reading>();
        try {
          if (reader) {
            by = "hash";
            const read = await reader.read(grab(), remembered.current);
            if (read.kind === "card") {
              names = [read.name];
              readings.set(read.name, {
                by: "hash",
                name: read.name,
                pick: read.printing,
              });
            } else if (read.kind === "nothing") names = [];
            else {
              unsure = true;
              setDelverWanted(true);
            }
            idle = read.kind === "nothing" ? idle + 1 : 0;
          }
          const delverNow =
            scanner &&
            (!reader ||
              (unsure && performance.now() - lastDelver >= DELVER_EVERY_MS));
          if (delverNow) {
            by = "delver";
            lastDelver = performance.now();
            const found = await watch(scanner, grab(), delverFirst);
            delverFirst = false;
            names = found.map((f) => f.card.name);
            for (const f of found)
              readings.set(f.card.name, { by: "delver", seen: f });
            unsure = false;
          }
        } catch (e) {
          if (stopped) return;
          setRefusal(`The scanner failed on a frame: ${message(e)}`);
          await sleep(1000);
          continue;
        }
        if (stopped) return;
        const took = performance.now() - t0;
        tracker.setOptions(TRACKING[settings.current.speed]);
        if (names) {
          for (const name of tracker.frame(names)) {
            const r = readings.get(name);
            if (r) void take(r);
          }
        }
        setInView({
          names: [...new Set(names ?? [])].map((name) => ({
            name,
            counted: tracker.holding(name),
          })),
          unsure,
          took,
          by,
        });
        const gap =
          by === "delver"
            ? GAP_MS
            : idle >= IDLE_FRAMES
              ? IDLE_GAP_MS
              : HASH_GAP_MS;
        await sleep(Math.max(gap, took));
      }
    })();
    return () => {
      stopped = true;
      setInView(null);
    };
  }, [running, canRead, camera]);

  const start = async () => {
    setRefusal(null);
    setSettingsOpen(false);
    // Made in the click, since a page may only start sound from a gesture.
    if (!audio) setAudio(new AudioContext());
    if (!camera) {
      try {
        setCamera(
          await navigator.mediaDevices.getUserMedia({
            video: { facingMode: "environment", width: { ideal: 1920 } },
          }),
        );
      } catch (e) {
        setRefusal(`No camera: ${message(e)}`);
        return;
      }
    }
    setRunning(true);
  };

  // The last card counted, when it went in: what Same again adds another of.
  const last =
    log[0]?.copy && !log[0].refused && !log[0].takenBack ? log[0] : null;

  /**
   * One more copy of the last card, without lifting it out of frame: for a
   * stack of the same card, which the tracker counts once.
   */
  const sameAgain = () => {
    if (!last?.copy) return;
    const { copy } = last;
    const refused = onAdd(copy);
    if (audio && sound) beep(audio, refused ? 220 : 1320, refused ? 250 : 90);
    nextId.current += 1;
    const entry: Entry = {
      ...last,
      id: nextId.current,
      refused,
      note: "Same again",
      takenBack: false,
    };
    setLog((l) => [entry, ...l]);
  };
  const sameAgainRef = useRef(sameAgain);
  sameAgainRef.current = sameAgain;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== " " || e.repeat || isTyping(e.target)) return;
      e.preventDefault();
      sameAgainRef.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  /**
   * The printing the user picked for a copy the hash reader put in by name:
   * the by-name copy out, that printing in.
   */
  const pickPrinting = (entry: Entry, p: HashPrinting) => {
    if (!entry.copy) return;
    const copy: ScannedCopy = {
      ...entry.copy,
      card: { kind: "printing", set: p.set, num: p.number, name: entry.name },
    };
    const out = onTakeBack(entry.copy);
    const refused = out ?? onAdd(copy);
    if (refused) {
      if (!out) onAdd(entry.copy);
      setRefusal(`Could not set ${entry.name}'s printing: ${refused}`);
      return;
    }
    setRefusal(null);
    remembered.current = p.set;
    setLog((l) =>
      l.map((e) =>
        e.id === entry.id ? { ...e, copy, choices: null, note: null } : e,
      ),
    );
    void printingsById([p.scryfall_id]).then(
      (m) => {
        const image = m.get(p.scryfall_id)?.image ?? null;
        setLog((l) => l.map((e) => (e.id === entry.id ? { ...e, image } : e)));
      },
      () => {},
    );
  };

  const takeBack = (entry: Entry) => {
    if (!entry.copy) return;
    const refused = onTakeBack(entry.copy);
    if (refused) setRefusal(`Could not take back ${entry.name}: ${refused}`);
    else {
      setRefusal(null);
      setLog((l) =>
        l.map((e) => (e.id === entry.id ? { ...e, takenBack: true } : e)),
      );
    }
  };

  /** Moves a logged copy elsewhere, say a pricey one to the trade binder. */
  const move = (entry: Entry, to: string | null) => {
    if (!entry.copy) return;
    const refused = onMove(entry.copy, to);
    if (refused) setRefusal(`Could not move ${entry.name}: ${refused}`);
    else {
      setRefusal(null);
      const copy = { ...entry.copy, at: to };
      setLog((l) => l.map((e) => (e.id === entry.id ? { ...e, copy } : e)));
    }
  };

  const counted = log.filter((e) => e.copy && !e.refused && !e.takenBack);
  const added = counted.length;
  const priceOf = (e: Entry) =>
    e.copy ? unitPrice(e.copy, prices, currency) : undefined;
  const priced = counted.flatMap((e) => priceOf(e) ?? []);
  const sessionWorth = priced.reduce((sum, p) => sum + p, 0);
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: the backdrop closes on a click, Escape does it by key
    // biome-ignore lint/a11y/useKeyWithClickEvents: Escape is handled on window
    <div
      className="details-backdrop"
      onClick={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        className="details-modal scan-modal"
        role="dialog"
        aria-label="Scan cards"
      >
        <div className="details-header">
          <h2>Scan cards</h2>
          <span className="muted">
            {[
              reader && `hash, ${reader.printings.toLocaleString()} printings`,
              scanner && `Delver X ${scanner.version}`,
            ]
              .filter(Boolean)
              .join(" · ")}
          </span>
          <button
            type="button"
            className="details-close"
            aria-label="Close"
            onClick={onClose}
          >
            ×
          </button>
        </div>
        <div className="scan-body">
          <div className="scan-source">
            <div className={`scan-view${running ? " live" : ""}`}>
              <video ref={video} autoPlay playsInline muted hidden={!camera} />
              {!camera && (
                <p className="muted">
                  One card at a time, whole in frame, on a plain background.
                </p>
              )}
            </div>
            <div className="scan-controls">
              {running ? (
                <button type="button" onClick={() => setRunning(false)}>
                  Pause
                </button>
              ) : (
                <button
                  type="button"
                  className="primary"
                  disabled={!canRead}
                  onClick={() => void start()}
                >
                  {camera ? "Resume" : "Start scanning"}
                </button>
              )}
              <button
                type="button"
                disabled={!last}
                title={
                  last
                    ? `One more ${last.name} (Space), for a stack of the same card`
                    : "Adds another of the last card scanned (Space)"
                }
                onClick={sameAgain}
              >
                Same again
              </button>
              <label className="scan-toggle">
                <input
                  type="checkbox"
                  checked={sound}
                  onChange={(e) => set({ sound: e.target.checked })}
                />
                Beep
              </label>
            </div>
            <ScanStatus
              boot={boot}
              hash={hash}
              running={running}
              inView={inView}
            />
            {refusal && (
              <p className="refusal" role="alert">
                {refusal}
              </p>
            )}
            <details
              className="scan-settings-fold"
              open={settingsOpen}
              onToggle={(e) => setSettingsOpen(e.currentTarget.open)}
            >
              <summary>
                Settings
                {!settingsOpen && (
                  <span className="muted">
                    {" "}
                    · into {at ?? UNSORTED}, {finish}, {speed}
                    {keepPrinting ? "" : ", by name"}, {model}
                  </span>
                )}
              </summary>
              <fieldset className="scan-settings">
                {/* A new model is a new tracker, which would count the card in view again. */}
                <ModelPicker
                  model={model}
                  onChange={setModel}
                  disabled={running}
                />
                <label className="field">
                  Into
                  <select
                    value={at ?? ""}
                    onChange={(e) => set({ at: e.target.value || null })}
                  >
                    <option value="">{UNSORTED}</option>
                    {places.map((p) => (
                      <option key={p.name} value={p.name}>
                        {p.name}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field">
                  Finish
                  <select
                    className="scan-finish"
                    value={finish}
                    onChange={(e) => set({ finish: e.target.value as Finish })}
                  >
                    <option value="nonfoil">nonfoil</option>
                    <option value="foil">foil</option>
                    <option value="etched">etched</option>
                  </select>
                </label>
                <label className="field">
                  Speed
                  <select
                    value={speed}
                    onChange={(e) => set({ speed: e.target.value as Speed })}
                  >
                    <option value="careful">
                      Careful: a card holds for two frames
                    </option>
                    <option value="fast">
                      Fast: the first frame that reads it
                    </option>
                  </select>
                </label>
                <label className="scan-toggle">
                  <input
                    type="checkbox"
                    checked={keepPrinting}
                    onChange={(e) => set({ keepPrinting: e.target.checked })}
                  />
                  Keep the printing it guesses
                </label>
                <p className="hint">
                  The card's name is reliable; which printing it is, is a guess
                  between reprints with the same art. Unticked, cards go in by
                  name.
                </p>
              </fieldset>
            </details>
          </div>
          <div className="scan-results">
            <h3>
              {added === 0
                ? "Nothing scanned yet"
                : `${added} ${added === 1 ? "copy" : "copies"} added`}
              {priced.length > 0 && (
                <span
                  className="muted"
                  title={
                    priced.length < added
                      ? `${added - priced.length} not priced: still being looked up, or Scryfall has no price for them`
                      : undefined
                  }
                >
                  {" "}
                  · {formatPrice(sessionWorth, currency)}
                  {priced.length < added ? "+" : ""}
                </span>
              )}
            </h3>
            <ol className="scan-log">
              {log.map((e) => (
                <LogRow
                  key={e.id}
                  entry={e}
                  price={priceOf(e)}
                  currency={currency}
                  places={places}
                  onMove={(to) => move(e, to)}
                  onPick={(p) => pickPrinting(e, p)}
                  onTakeBack={() => takeBack(e)}
                />
              ))}
            </ol>
          </div>
        </div>
      </div>
    </div>
  );
}

function ScanStatus({
  boot,
  hash,
  running,
  inView,
}: {
  boot: Boot;
  hash: HashBoot;
  running: boolean;
  inView: InView | null;
}) {
  const hashUp = hash.phase === "ready";
  const delver =
    boot.phase === "booting"
      ? `${hashUp ? "Starting Delver for the cards it cannot read" : "Starting the scanner"}: ${boot.stage} ${boot.percent}%`
      : null;
  const timing = inView
    ? ` (${Math.round(inView.took)} ms a frame, ${inView.by === "hash" ? "hash" : "Delver"})`
    : "";
  let text: ReactNode;
  if (hash.phase === "opening")
    text = <Waiting>Loading the card index…</Waiting>;
  else if (!hashUp && delver) text = <Waiting>{delver}</Waiting>;
  else if (!hashUp && boot.phase === "failed")
    text = `The scanner failed: ${boot.message}`;
  else if (!running) text = "Paused.";
  else if (!inView) text = "Looking…";
  else if (inView.unsure)
    text = (
      <Waiting>{`Something card-shaped, not read yet${delver ? `. ${delver}` : ""}${timing}`}</Waiting>
    );
  else if (inView.names.length === 0) text = `No card in view${timing}.`;
  else {
    const held = inView.names.filter((n) => n.counted).map((n) => n.name);
    const reading = inView.names.filter((n) => !n.counted).map((n) => n.name);
    text = [
      held.length > 0 &&
        `${held.join(", ")} counted: take it away before the next copy.`,
      reading.length > 0 && `Reading ${reading.join(", ")}…`,
    ]
      .filter(Boolean)
      .join(" ");
  }
  return (
    <p className="scan-status" role="status">
      {text}
    </p>
  );
}

function LogRow({
  entry,
  price,
  currency,
  places,
  onMove,
  onPick,
  onTakeBack,
}: {
  entry: Entry;
  price: number | undefined;
  currency: Currency;
  places: readonly Place[];
  onMove: (to: string | null) => void;
  onPick: (printing: HashPrinting) => void;
  onTakeBack: () => void;
}) {
  const live = entry.copy !== null && !entry.refused && !entry.takenBack;
  const { copy } = entry;
  let detail: ReactNode = <Waiting>Naming the printing…</Waiting>;
  if (copy) {
    const printing =
      copy.card.kind === "printing"
        ? `${copy.card.set.toUpperCase()} #${copy.card.num}`
        : "any printing";
    const finish = copy.finish === "nonfoil" ? "" : `, ${copy.finish}`;
    detail = live
      ? `${printing}${finish}`
      : `${printing}${finish} → ${copy.at ?? UNSORTED}`;
  }
  return (
    <li
      className={
        entry.refused || entry.takenBack ? "scan-entry gone" : "scan-entry"
      }
    >
      {entry.image ? (
        <img crossOrigin="anonymous" src={entry.image} alt="" />
      ) : (
        <div className="scan-noimage" />
      )}
      <div className="scan-entry-text">
        <strong>{entry.name}</strong>
        <span className="muted">{detail}</span>
        {entry.note && <span className="muted">{entry.note}</span>}
        {entry.refused && (
          <span className="refusal-inline">Not added: {entry.refused}</span>
        )}
        {entry.takenBack && <span className="muted">Taken back</span>}
      </div>
      {price !== undefined && (
        <span
          className="scan-price"
          title={
            copy?.card.kind === "name"
              ? "As Scryfall's usual printing"
              : undefined
          }
        >
          {formatPrice(price, currency)}
        </span>
      )}
      {live && copy && (
        <div className="scan-entry-actions">
          {entry.choices && copy.card.kind === "name" && (
            <select
              className="scan-move"
              aria-label={`Which printing ${entry.name} is`}
              value=""
              onChange={(e) => {
                const p = entry.choices?.find(
                  (c) => c.scryfall_id === e.target.value,
                );
                if (p) onPick(p);
              }}
            >
              <option value="">Printing?</option>
              {entry.choices.map((c) => (
                <option key={c.scryfall_id} value={c.scryfall_id}>
                  {c.set.toUpperCase()} #{c.number}
                </option>
              ))}
            </select>
          )}
          <select
            className="scan-move"
            aria-label={`Where ${entry.name} goes`}
            value={copy.at ?? ""}
            onChange={(e) => onMove(e.target.value || null)}
          >
            <option value="">{UNSORTED}</option>
            {places.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name}
              </option>
            ))}
          </select>
          <button type="button" className="small" onClick={onTakeBack}>
            Take back
          </button>
        </div>
      )}
    </li>
  );
}

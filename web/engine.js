/* Pure learning & review session engine + localStorage Outbox for memup (zero DOM dependencies). */

export function normalizeAnswer(s) {
  return String(s ?? "")
    .trim()
    .toLowerCase()
    .replace(/\s+/g, " ")
    .replace(/^[\p{P}\p{S}]+|[\p{P}\p{S}]+$/gu, "")
    .trim();
}

export function levenshtein(a, b) {
  const m = a.length;
  const n = b.length;
  if (m === 0) return n;
  if (n === 0) return m;
  let prev = new Array(n + 1);
  let curr = new Array(n + 1);
  for (let j = 0; j <= n; j++) prev[j] = j;
  for (let i = 1; i <= m; i++) {
    curr[0] = i;
    for (let j = 1; j <= n; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
    }
    [prev, curr] = [curr, prev];
  }
  return prev[n];
}

/**
 * "Almost correct" rule (Sprint 2 v1.1, Section 2.3 & 9.6):
 * exact Levenshtein distance === 1 (insert, delete, or substitute 1 char)
 * when normalized target length >= 5.
 */
export function isAlmost(input, target) {
  const a = normalizeAnswer(input);
  const b = normalizeAnswer(target);
  if (b.length < 5 || a === b) return false;
  return levenshtein(a, b) === 1;
}

export function meaningDisplay(word) {
  const m1 = String(word?.meaning_vi ?? "").trim();
  if (m1) return m1;
  const m2 = String(word?.meaning_vi_ai ?? "").trim();
  return m2;
}

/**
 * Review exercise type by current SRS level (Section 2.4).
 */
export function reviewKindForLevel(level, rnd = Math.random) {
  const lvl = Number(level) || 1;
  if (lvl <= 1) return rnd() < 0.5 ? "mc_en_vi" : "mc_vi_en";
  if (lvl === 2) return "listen_choose";
  if (lvl === 3) return "type_vi_en";
  if (lvl === 4) return "listen_type";
  return rnd() < 0.5 ? "type_vi_en" : "listen_type";
}

function generateUuid() {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return "xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx".replace(/[xy]/g, (c) => {
    const r = (Math.random() * 16) | 0;
    const v = c === "x" ? r : (r & 0x3) | 0x8;
    return v.toString(16);
  });
}

function shuffleWith(arr, rnd) {
  const out = arr.slice();
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

function canPlayAudioFor(word, opts) {
  const ttsOk = opts.ttsAvailable !== false;
  return Boolean(ttsOk || (word && word.audio_url));
}

function hasValidDistractors(distractors, kind) {
  if (!distractors) return false;
  if (kind === "mc_en_vi") {
    return Array.isArray(distractors.meanings_vi) && distractors.meanings_vi.length >= 3;
  }
  if (kind === "mc_vi_en" || kind === "listen_choose") {
    return Array.isArray(distractors.words) && distractors.words.length >= 3;
  }
  return true;
}

function resolveKind(desiredKind, item, opts) {
  let kind = desiredKind;
  if (kind === "listen_choose" && !canPlayAudioFor(item.word, opts)) {
    kind = "mc_vi_en";
  }
  if (kind === "listen_type" && !canPlayAudioFor(item.word, opts)) {
    kind = "type_vi_en";
  }
  if (
    (kind === "mc_en_vi" || kind === "mc_vi_en" || kind === "listen_choose") &&
    !hasValidDistractors(item.distractors, kind)
  ) {
    kind = "type_vi_en";
  }
  return kind;
}

function stepToKind(step) {
  switch (step) {
    case 1:
      return "mc_en_vi";
    case 2:
      return "mc_vi_en";
    case 3:
      return "listen_choose";
    default:
      return "type_vi_en";
  }
}

function buildOptions(kind, item, rnd) {
  if (kind === "mc_en_vi") {
    const correct = meaningDisplay(item.word);
    return shuffleWith([correct, ...item.distractors.meanings_vi.slice(0, 3)], rnd);
  }
  if (kind === "mc_vi_en" || kind === "listen_choose") {
    const correct = item.word.word;
    return shuffleWith([correct, ...item.distractors.words.slice(0, 3)], rnd);
  }
  return undefined;
}

function buildExerciseObject(entry, kind, rnd) {
  const options = buildOptions(kind, entry, rnd);
  const prompt =
    kind === "mc_en_vi"
      ? entry.word.word
      : kind === "mc_vi_en" || kind === "type_vi_en"
      ? meaningDisplay(entry.word)
      : "";
  return {
    wordId: entry.word.id,
    word: entry.word,
    kind,
    step: entry.step,
    level: entry.progress ? entry.progress.level : undefined,
    prompt,
    options,
    audioUrl: entry.word.audio_url || null,
    almostUsed: false,
  };
}

/**
 * Create a new-word learning session (4 steps per word, interleaved queue).
 */
export function createLearnSession(items, opts = {}) {
  const rnd = opts.rnd || Math.random;
  const uuidFn = opts.uuid || generateUuid;
  const entries = items.map((it) => ({
    wordId: it.word.id,
    word: it.word,
    distractors: it.distractors || null,
    step: 1,
    mistakes: 0,
    planted: false,
  }));

  return {
    mode: "learn",
    opts: { ttsAvailable: opts.ttsAvailable !== false },
    rnd,
    uuidFn,
    entries,
    queue: entries.slice(),
    current: null,
    currentEntry: null,
    lastWordId: null,
    totalMistakes: 0,
    plantedCount: 0,
  };
}

/**
 * Create a review session (1 exercise per word based on SRS level; wrong answers repeat after 3 others).
 */
export function createReviewSession(items, opts = {}) {
  const rnd = opts.rnd || Math.random;
  const uuidFn = opts.uuid || generateUuid;
  const entries = items.map((it) => {
    const desired = reviewKindForLevel(it.progress?.level || 1, rnd);
    const kind = resolveKind(desired, it, { ttsAvailable: opts.ttsAvailable !== false });
    return {
      wordId: it.word.id,
      word: it.word,
      distractors: it.distractors || null,
      progress: it.progress,
      reviewKind: kind,
      firstAttemptDone: false,
      firstTryCorrect: true,
      mistakes: 0,
      completed: false,
    };
  });

  return {
    mode: "review",
    opts: { ttsAvailable: opts.ttsAvailable !== false },
    rnd,
    uuidFn,
    entries,
    queue: entries.slice(),
    current: null,
    currentEntry: null,
    lastWordId: null,
    totalMistakes: 0,
    completedCount: 0,
    firstTryCorrectCount: 0,
  };
}

/**
 * Pick the next exercise from the session queue, avoiding consecutive identical wordId
 * whenever more than 1 word remains in the queue.
 */
export function nextExercise(session) {
  if (session.current) {
    return session.current;
  }
  if (session.queue.length === 0) {
    return null;
  }

  let pickIdx = 0;
  if (session.queue.length > 1 && session.queue[0].wordId === session.lastWordId) {
    const altIdx = session.queue.findIndex((e) => e.wordId !== session.lastWordId);
    if (altIdx !== -1) {
      pickIdx = altIdx;
    }
  }

  const [entry] = session.queue.splice(pickIdx, 1);
  const kind =
    session.mode === "learn"
      ? resolveKind(stepToKind(entry.step), entry, session.opts)
      : entry.reviewKind;

  const exercise = buildExerciseObject(entry, kind, session.rnd);
  session.current = exercise;
  session.currentEntry = entry;
  session.lastWordId = entry.wordId;
  return exercise;
}

function checkExerciseAnswer(exercise, rawAnswer) {
  const { kind, word } = exercise;
  if (kind === "mc_en_vi") {
    const expected = meaningDisplay(word);
    return {
      correct: normalizeAnswer(rawAnswer) === normalizeAnswer(expected),
      almost: false,
      correctAnswer: expected,
    };
  }
  if (kind === "mc_vi_en" || kind === "listen_choose") {
    const expected = word.word;
    return {
      correct: normalizeAnswer(rawAnswer) === normalizeAnswer(expected),
      almost: false,
      correctAnswer: expected,
    };
  }

  // Typing exercises: type_vi_en or listen_type
  const expected = word.word;
  const normInput = normalizeAnswer(rawAnswer);
  const targets = [word.word_key || word.word];
  if (word.lemma) {
    targets.push(word.lemma);
  }
  const exact = targets.some((t) => normalizeAnswer(t) === normInput);
  if (exact) {
    return { correct: true, almost: false, correctAnswer: expected };
  }

  // One retry allowed on Levenshtein === 1 for words with normalized length >= 5.
  if (!exercise.almostUsed) {
    const almost = targets.some((t) => isAlmost(normInput, t));
    if (almost) {
      return { correct: false, almost: true, correctAnswer: expected };
    }
  }

  return { correct: false, almost: false, correctAnswer: expected };
}

/**
 * Submit an answer for the active exercise.
 * Returns { correct, almost, correctAnswer, event?, done }.
 */
export function submitAnswer(session, answer) {
  if (!session.current || !session.currentEntry) {
    throw new Error("No active exercise; call nextExercise(session) first.");
  }

  const exercise = session.current;
  const entry = session.currentEntry;
  const check = checkExerciseAnswer(exercise, answer);

  if (check.almost) {
    exercise.almostUsed = true;
    return {
      correct: false,
      almost: true,
      correctAnswer: check.correctAnswer,
      done: false,
    };
  }

  // Exercise is now resolved (either correct or wrong).
  session.current = null;
  session.currentEntry = null;
  let event = undefined;

  if (session.mode === "learn") {
    if (check.correct) {
      if (entry.step >= 4) {
        entry.planted = true;
        session.plantedCount += 1;
        event = {
          type: "plant",
          word_id: entry.wordId,
          result_id: session.uuidFn(),
          mistakes: entry.mistakes,
        };
      } else {
        entry.step += 1;
        session.queue.push(entry);
      }
    } else {
      entry.mistakes += 1;
      session.totalMistakes += 1;
      entry.step = Math.max(1, entry.step - 1);
      // Re-insert after 2 other words.
      const insertAt = Math.min(2, session.queue.length);
      session.queue.splice(insertAt, 0, entry);
    }
  } else {
    // Review mode
    if (check.correct) {
      if (!entry.firstAttemptDone) {
        entry.firstAttemptDone = true;
        entry.firstTryCorrect = true;
        session.firstTryCorrectCount += 1;
      }
      entry.completed = true;
      session.completedCount += 1;
      event = {
        type: "review_result",
        word_id: entry.wordId,
        result_id: session.uuidFn(),
        first_try_correct: entry.firstTryCorrect,
      };
    } else {
      if (!entry.firstAttemptDone) {
        entry.firstAttemptDone = true;
        entry.firstTryCorrect = false;
      }
      entry.mistakes += 1;
      session.totalMistakes += 1;
      // Re-insert after 3 other words.
      const insertAt = Math.min(3, session.queue.length);
      session.queue.splice(insertAt, 0, entry);
    }
  }

  return {
    correct: check.correct,
    almost: false,
    correctAnswer: check.correctAnswer,
    event,
    done: session.queue.length === 0,
  };
}

/**
 * Persistent FIFO outbox backed by localStorage (or injectable storage for tests).
 * Deduplicates by `result_id` and retries transient failures with backoff.
 */
export class Outbox {
  constructor(storageKey = "memup_outbox_v1", storage = null) {
    this.storageKey = storageKey;
    this.storage =
      storage ||
      (typeof globalThis !== "undefined" && globalThis.localStorage
        ? globalThis.localStorage
        : null);
    this._flushing = false;
    this._items = this._load();
  }

  _load() {
    if (!this.storage) return [];
    try {
      const raw = this.storage.getItem(this.storageKey);
      if (!raw) return [];
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  }

  _save() {
    if (!this.storage) return;
    try {
      this.storage.setItem(this.storageKey, JSON.stringify(this._items));
    } catch {
      // ignore quota errors
    }
  }

  pendingCount() {
    return this._items.length;
  }

  enqueue(ev) {
    if (!ev || !ev.result_id) return false;
    if (this._items.some((item) => item.result_id === ev.result_id)) {
      return false;
    }
    this._items.push({ ...ev, attempts: 0 });
    this._save();
    return true;
  }

  async flush(fetchFn, opts = {}) {
    if (this._flushing) return { sent: 0, remaining: this._items.length };
    this._flushing = true;
    const sleepFn =
      opts.sleep || ((ms) => new Promise((resolve) => setTimeout(resolve, ms)));
    const maxRetries = opts.maxRetries ?? 2;

    let sent = 0;
    try {
      while (this._items.length > 0) {
        const ev = this._items[0];
        let endpoint;
        let body;
        if (ev.type === "plant") {
          endpoint = "/api/learn/plant";
          body = {
            word_id: ev.word_id,
            result_id: ev.result_id,
            mistakes: ev.mistakes ?? 0,
          };
        } else if (ev.type === "pattern_plant") {
          endpoint = "/api/patterns/plant";
          body = {
            pattern_code: ev.pattern_code,
            result_id: ev.result_id,
            mistakes: ev.mistakes ?? 0,
          };
        } else if (ev.type === "pattern_result") {
          endpoint = "/api/patterns/result";
          body = {
            pattern_code: ev.pattern_code,
            result_id: ev.result_id,
            first_try_correct: Boolean(ev.first_try_correct),
            resolves_mistake_ids: Array.isArray(ev.resolves_mistake_ids)
              ? ev.resolves_mistake_ids
              : [],
            resolve_only: Boolean(ev.resolve_only),
          };
        } else if (ev.type === "mistake") {
          endpoint = "/api/mistakes";
          body = {
            pattern_code: ev.pattern_code,
            word_id: ev.word_id || null,
            exercise_kind: ev.exercise_kind,
            user_text: ev.user_text,
            self_graded: ev.self_graded !== false,
          };
        } else {
          endpoint = "/api/review/result";
          body = {
            word_id: ev.word_id,
            result_id: ev.result_id,
            first_try_correct: Boolean(ev.first_try_correct),
          };
        }

        let delivered = false;
        let permanentDrop = false;

        for (let attempt = 0; attempt <= maxRetries; attempt++) {
          try {
            const resp = await fetchFn(endpoint, {
              method: "POST",
              headers: {
                "Content-Type": "application/json",
                Accept: "application/json",
                "X-Requested-With": "memup",
              },
              credentials: "same-origin",
              body: JSON.stringify(body),
            });

            if (resp && resp.ok) {
              delivered = true;
              break;
            }
            // Permanent client error (e.g. 400/404) — drop to avoid blocking queue forever.
            if (resp && resp.status >= 400 && resp.status < 500 && resp.status !== 401 && resp.status !== 429) {
              permanentDrop = true;
              break;
            }
          } catch {
            // network error -> retry with backoff
          }

          if (attempt < maxRetries) {
            const delayMs = opts.baseDelayMs
              ? opts.baseDelayMs * Math.pow(2, attempt)
              : 1000 * Math.pow(2, attempt);
            await sleepFn(delayMs);
          }
        }

        if (delivered || permanentDrop) {
          this._items.shift();
          this._save();
          if (delivered) sent += 1;
        } else {
          ev.attempts = (ev.attempts || 0) + 1;
          this._save();
          break;
        }
      }
    } finally {
      this._flushing = false;
    }

    return { sent, remaining: this._items.length };
  }
}

/* ===========================
 * Sprint 3: Pattern Session Engine (F2)
 * =========================== */

export function normalizeSentence(s) {
  return String(s ?? "")
    .replace(/[\u2019\u2018`]/g, "'")
    .trim()
    .toLowerCase()
    .replace(/\s+/g, " ")
    .replace(/[.?!]+$/g, "")
    .trim();
}

export function isAiGradedKind(kind) {
  return kind === "translate" || kind === "compose";
}

/**
 * Create a pure pattern practice session from `GET /api/patterns/session` items.
 */
export function createPatternSession(items, opts = {}) {
  const uuidFn = opts.uuid || generateUuid;
  const entries = (items || []).map((item, idx) => ({
    item,
    index: idx,
    slotKind: item.slot_kind || "due",
    patternCode: item.pattern_code,
    firstAttemptDone: false,
    firstTryCorrect: true,
    almostUsed: false,
    completed: false,
  }));

  const newPatterns = new Map();
  const duePatterns = new Map();
  const resolvedMistakesByPattern = new Map();

  for (const e of entries) {
    if (e.slotKind === "new") {
      const st = newPatterns.get(e.patternCode) || {
        total: 0,
        completed: 0,
        mistakes: 0,
        emitted: false,
      };
      st.total += 1;
      newPatterns.set(e.patternCode, st);
    } else if (e.slotKind === "due") {
      const st = duePatterns.get(e.patternCode) || {
        total: 0,
        completed: 0,
        firstTryCorrect: true,
        emitted: false,
      };
      st.total += 1;
      duePatterns.set(e.patternCode, st);
    }
  }

  return {
    mode: "pattern",
    uuidFn,
    entries,
    queue: entries.slice(),
    current: null,
    newPatterns,
    duePatterns,
    resolvedMistakesByPattern,
    totalItems: entries.length,
    completedItems: 0,
    plantedPatterns: [],
    reviewedPatterns: [],
    newMistakesCount: 0,
  };
}

export function nextPatternExercise(session) {
  if (session.current) return session.current.item;
  if (session.queue.length === 0) return null;
  session.current = session.queue.shift();
  session.current.almostUsed = false;
  return session.current.item;
}

export function isPatternSessionDone(session) {
  return !session.current && session.queue.length === 0;
}

/**
 * Submit an answer for the current pattern exercise.
 * - For `pick_intent`: `input` is option id string or `{ answer }`.
 * - For `fill_blank`: `input` is typed string or `{ answer }`.
 * - For `reorder`: `input` is string or token array or `{ answer }`.
 * - For `translate` / `compose`: `input` is `{ correct, selfGraded?, userText? }`.
 */
export function submitPatternAnswer(session, input) {
  const entry = session.current;
  if (!entry) {
    throw new Error("No active pattern exercise");
  }
  const item = entry.item;
  const kind = item.kind;
  const events = [];

  if (isAiGradedKind(kind)) {
    const payload = typeof input === "object" && input !== null ? input : { correct: Boolean(input) };
    const correct = Boolean(payload.correct);
    const selfGraded = Boolean(payload.selfGraded);

    if (!entry.firstAttemptDone) {
      entry.firstAttemptDone = true;
      entry.firstTryCorrect = correct;
    }

    if (!correct) {
      session.newMistakesCount += 1;
      if (entry.slotKind === "due") {
        const dst = session.duePatterns.get(entry.patternCode);
        if (dst) dst.firstTryCorrect = false;
      }
      if (selfGraded) {
        events.push({
          type: "mistake",
          result_id: session.uuidFn(),
          pattern_code: entry.patternCode,
          word_id: item.word_id || null,
          exercise_kind: kind,
          user_text: String(payload.userText || "").trim() || "(tự chấm sai)",
          self_graded: true,
        });
      }
    }

    // AI-graded / self-graded items are NEVER re-queued in the same session.
    entry.completed = true;
    session.completedItems += 1;
    session.current = null;
    finalizePatternEntry(session, entry, events);

    return {
      status: correct ? "correct" : "wrong",
      requeued: false,
      events,
      done: isPatternSessionDone(session),
    };
  }

  // Self-graded (code-graded) exercises: pick_intent, fill_blank, reorder
  const rawAnswer =
    typeof input === "object" && input !== null && !Array.isArray(input)
      ? input.answer
      : input;

  let status = "wrong";
  if (kind === "pick_intent") {
    const expected = item.pick_intent?.answer_id;
    status = String(rawAnswer ?? "") === String(expected ?? "") ? "correct" : "wrong";
  } else if (kind === "fill_blank") {
    const expected = item.fill_blank?.answer ?? "";
    const normIn = normalizeAnswer(rawAnswer);
    const normExp = normalizeAnswer(expected);
    if (normIn === normExp) {
      status = "correct";
    } else if (!entry.almostUsed && isAlmost(rawAnswer, expected)) {
      entry.almostUsed = true;
      return {
        status: "almost",
        requeued: false,
        events,
        done: false,
      };
    } else {
      status = "wrong";
    }
  } else if (kind === "reorder") {
    const joined = Array.isArray(rawAnswer) ? rawAnswer.join(" ") : String(rawAnswer ?? "");
    const expected = item.reorder?.answer ?? "";
    status = normalizeSentence(joined) === normalizeSentence(expected) ? "correct" : "wrong";
  }

  const isFirstAttempt = !entry.firstAttemptDone;
  if (isFirstAttempt) {
    entry.firstAttemptDone = true;
    entry.firstTryCorrect = status === "correct";
  }

  if (status === "correct") {
    entry.completed = true;
    session.completedItems += 1;
    session.current = null;
    finalizePatternEntry(session, entry, events);
    return {
      status: "correct",
      requeued: false,
      events,
      done: isPatternSessionDone(session),
    };
  }

  // Wrong on code-graded item -> mark pattern mistake and re-insert after 3 items.
  if (entry.slotKind === "new") {
    const nst = session.newPatterns.get(entry.patternCode);
    if (nst) nst.mistakes += 1;
  } else if (entry.slotKind === "due") {
    const dst = session.duePatterns.get(entry.patternCode);
    if (dst) dst.firstTryCorrect = false;
  }

  session.current = null;
  const insertAt = Math.min(3, session.queue.length);
  session.queue.splice(insertAt, 0, entry);

  return {
    status: "wrong",
    requeued: true,
    events,
    done: false,
  };
}

function finalizePatternEntry(session, entry, events) {
  const code = entry.patternCode;

  if (entry.slotKind === "new") {
    const nst = session.newPatterns.get(code);
    if (nst) {
      nst.completed += 1;
      if (!nst.emitted && nst.completed >= nst.total) {
        nst.emitted = true;
        session.plantedPatterns.push(code);
        events.push({
          type: "pattern_plant",
          pattern_code: code,
          result_id: session.uuidFn(),
          mistakes: nst.mistakes,
        });
      }
    }
    return;
  }

  if (entry.slotKind === "mistake") {
    if (entry.firstTryCorrect && entry.item.mistake_id) {
      const list = session.resolvedMistakesByPattern.get(code) || [];
      if (!list.includes(entry.item.mistake_id)) {
        list.push(entry.item.mistake_id);
      }
      session.resolvedMistakesByPattern.set(code, list);

      // If this pattern has no `due` items in this session, emit resolve_only right away.
      if (!session.duePatterns.has(code)) {
        events.push({
          type: "pattern_result",
          pattern_code: code,
          result_id: session.uuidFn(),
          first_try_correct: true,
          resolves_mistake_ids: [entry.item.mistake_id],
          resolve_only: true,
        });
      }
    }
    return;
  }

  if (entry.slotKind === "due") {
    const dst = session.duePatterns.get(code);
    if (dst) {
      dst.completed += 1;
      if (!dst.emitted && dst.completed >= dst.total) {
        dst.emitted = true;
        session.reviewedPatterns.push({
          pattern_code: code,
          first_try_correct: dst.firstTryCorrect,
        });
        const resolves = session.resolvedMistakesByPattern.get(code) || [];
        events.push({
          type: "pattern_result",
          pattern_code: code,
          result_id: session.uuidFn(),
          first_try_correct: dst.firstTryCorrect,
          resolves_mistake_ids: resolves,
          resolve_only: false,
        });
      }
    }
  }
}

import test from "node:test";
import assert from "node:assert/strict";
import {
  normalizeAnswer,
  isAlmost,
  reviewKindForLevel,
  createLearnSession,
  createReviewSession,
  nextExercise,
  submitAnswer,
  Outbox,
} from "./engine.js";

function makeWord(id, word, meaning_vi, opts = {}) {
  return {
    word: {
      id,
      word,
      word_key: word.toLowerCase(),
      lemma: opts.lemma ?? word.toLowerCase(),
      meaning_vi,
      meaning_vi_ai: opts.meaning_vi_ai ?? null,
      audio_url: opts.audio_url ?? null,
    },
    distractors:
      opts.distractors === undefined
        ? {
            meanings_vi: ["nghĩa sai 1", "nghĩa sai 2", "nghĩa sai 3"],
            words: ["wrong1", "wrong2", "wrong3"],
          }
        : opts.distractors,
    progress: opts.progress ?? null,
  };
}

function makeMemoryStorage() {
  const store = new Map();
  return {
    getItem(k) {
      return store.has(k) ? store.get(k) : null;
    },
    setItem(k, v) {
      store.set(k, String(v));
    },
  };
}

test("normalizeAnswer and isAlmost follow Levenshtein=1 for length >= 5", () => {
  assert.equal(normalizeAnswer("  Invoice!! "), "invoice");
  assert.equal(normalizeAnswer("  according   to. "), "according to");

  // Length >= 5 and distance === 1 -> almost
  assert.equal(isAlmost("invoic", "invoice"), true);
  assert.equal(isAlmost("invoicce", "invoice"), true);
  assert.equal(isAlmost("invoise", "invoice"), true);

  // Distance >= 2 -> false
  assert.equal(isAlmost("invxxce", "invoice"), false);
  // Short word (< 5 chars) -> false even at distance 1
  assert.equal(isAlmost("boak", "book"), false);
  // Exact match -> false (it's correct, not almost)
  assert.equal(isAlmost("invoice", "invoice"), false);
});

test("reviewKindForLevel maps levels 1..6 according to spec", () => {
  assert.equal(reviewKindForLevel(1, () => 0.1), "mc_en_vi");
  assert.equal(reviewKindForLevel(1, () => 0.9), "mc_vi_en");
  assert.equal(reviewKindForLevel(2), "listen_choose");
  assert.equal(reviewKindForLevel(3), "type_vi_en");
  assert.equal(reviewKindForLevel(4), "listen_type");
  assert.equal(reviewKindForLevel(5, () => 0.1), "type_vi_en");
  assert.equal(reviewKindForLevel(6, () => 0.9), "listen_type");
});

test("learn session never asks same word twice in a row, steps back on mistake, and emits one plant event", () => {
  let uuidCounter = 0;
  const items = [
    makeWord("w1", "invoice", "hóa đơn"),
    makeWord("w2", "ticket", "vé"),
    makeWord("w3", "coffee", "cà phê"),
  ];
  const session = createLearnSession(items, {
    ttsAvailable: true,
    rnd: () => 0.5,
    uuid: () => `uuid-${++uuidCounter}`,
  });

  // Step 1 for w1 -> correct (advances to step 2)
  let ex = nextExercise(session);
  assert.equal(ex.wordId, "w1");
  assert.equal(ex.kind, "mc_en_vi");
  let res = submitAnswer(session, "hóa đơn");
  assert.equal(res.correct, true);
  assert.equal(res.event, undefined);

  // Next word must NOT be w1
  ex = nextExercise(session);
  assert.equal(ex.wordId, "w2");
  // Fail w2 on step 1 -> stays at step 1, reinserted after 2 other words
  res = submitAnswer(session, "nghĩa sai 1");
  assert.equal(res.correct, false);
  assert.equal(session.queue[2].wordId, "w2");

  // Run remaining exercises answering correctly; verify no consecutive duplicates while >1 word remains
  const plantEvents = [];
  let prevId = "w2";
  while (true) {
    const remainingWords = session.queue.length;
    const next = nextExercise(session);
    if (!next) break;
    if (remainingWords > 1) {
      assert.notEqual(next.wordId, prevId);
    }
    prevId = next.wordId;

    const answer =
      next.kind === "mc_en_vi" ? next.word.meaning_vi : next.word.word;
    const out = submitAnswer(session, answer);
    assert.equal(out.correct, true);
    if (out.event) plantEvents.push(out.event);
  }

  assert.equal(plantEvents.length, 3);
  const w2Event = plantEvents.find((e) => e.word_id === "w2");
  assert.equal(w2Event.type, "plant");
  assert.equal(w2Event.mistakes, 1);
});

test("typing almost-correct allows exactly one retry before counting as wrong", () => {
  const items = [makeWord("w1", "invoice", "hóa đơn", { distractors: null })];
  const session = createLearnSession(items, { ttsAvailable: false });

  // Without distractors, MC degrades to type_vi_en
  const ex = nextExercise(session);
  assert.equal(ex.kind, "type_vi_en");

  // First typo (distance 1, len >= 5) -> almost = true, retry allowed
  const first = submitAnswer(session, "invoise");
  assert.equal(first.correct, false);
  assert.equal(first.almost, true);

  // Second typo (even distance 1 again) -> counts as wrong now
  const second = submitAnswer(session, "invoic");
  assert.equal(second.correct, false);
  assert.equal(second.almost, false);
  assert.equal(session.totalMistakes, 1);
});

test("audio exercises degrade to text exercises when ttsAvailable is false and audio_url is null", () => {
  const items = [
    makeWord("w1", "ticket", "vé", {
      audio_url: null,
      progress: { level: 2 },
    }),
    makeWord("w2", "coffee", "cà phê", {
      audio_url: null,
      progress: { level: 4 },
    }),
  ];
  const session = createReviewSession(items, { ttsAvailable: false });

  const ex1 = nextExercise(session);
  assert.equal(ex1.wordId, "w1");
  assert.equal(ex1.kind, "mc_vi_en"); // listen_choose -> mc_vi_en
  submitAnswer(session, "ticket");

  const ex2 = nextExercise(session);
  assert.equal(ex2.wordId, "w2");
  assert.equal(ex2.kind, "type_vi_en"); // listen_type -> type_vi_en
});

test("review session re-asks wrong word after 3 others and sends first_try_correct=false", () => {
  const items = [
    makeWord("w1", "apple", "táo", { progress: { level: 3 } }),
    makeWord("w2", "bread", "bánh mì", { progress: { level: 3 } }),
    makeWord("w3", "chair", "ghế", { progress: { level: 3 } }),
    makeWord("w4", "drink", "đồ uống", { progress: { level: 3 } }),
  ];
  const session = createReviewSession(items, { ttsAvailable: true });

  // Answer w1 wrongly -> re-inserted after 3 others (index 3)
  let ex = nextExercise(session);
  assert.equal(ex.wordId, "w1");
  let res = submitAnswer(session, "wrongword");
  assert.equal(res.correct, false);
  assert.equal(res.event, undefined);
  assert.equal(session.queue[3].wordId, "w1");

  // Answer w2, w3, w4 correctly, then w1 correctly
  const events = [];
  while (true) {
    ex = nextExercise(session);
    if (!ex) break;
    res = submitAnswer(session, ex.word.word);
    assert.equal(res.correct, true);
    if (res.event) events.push(res.event);
  }

  assert.equal(events.length, 4);
  const w1Ev = events.find((e) => e.word_id === "w1");
  assert.equal(w1Ev.type, "review_result");
  assert.equal(w1Ev.first_try_correct, false);
  const w2Ev = events.find((e) => e.word_id === "w2");
  assert.equal(w2Ev.first_try_correct, true);
});

test("Outbox persists failed events across reloads, dedupes by result_id, and flushes in order", async () => {
  const storage = makeMemoryStorage();
  const box1 = new Outbox("test_outbox", storage);

  assert.equal(
    box1.enqueue({ type: "plant", word_id: "w1", result_id: "r1", mistakes: 0 }),
    true
  );
  // Duplicate result_id ignored
  assert.equal(
    box1.enqueue({ type: "plant", word_id: "w1", result_id: "r1", mistakes: 0 }),
    false
  );
  assert.equal(
    box1.enqueue({
      type: "review_result",
      word_id: "w2",
      result_id: "r2",
      first_try_correct: true,
    }),
    true
  );
  assert.equal(box1.pendingCount(), 2);

  // First flush fails with network error -> both events stay persisted
  const failRes = await box1.flush(
    async () => {
      throw new Error("offline");
    },
    { maxRetries: 1, baseDelayMs: 1, sleep: async () => {} }
  );
  assert.equal(failRes.sent, 0);
  assert.equal(failRes.remaining, 2);

  // Reload Outbox from same storage and flush successfully
  const box2 = new Outbox("test_outbox", storage);
  assert.equal(box2.pendingCount(), 2);
  const calls = [];
  const okRes = await box2.flush(
    async (url, init) => {
      calls.push({ url, body: JSON.parse(init.body) });
      return { ok: true, status: 200 };
    },
    { maxRetries: 0 }
  );
  assert.equal(okRes.sent, 2);
  assert.equal(okRes.remaining, 0);
  assert.equal(calls.length, 2);
  assert.equal(calls[0].url, "/api/learn/plant");
  assert.equal(calls[0].body.result_id, "r1");
  assert.equal(calls[1].url, "/api/review/result");
  assert.equal(calls[1].body.result_id, "r2");
});

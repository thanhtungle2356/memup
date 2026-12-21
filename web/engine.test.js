import test from "node:test";
import assert from "node:assert/strict";
import {
  normalizeAnswer,
  normalizeSentence,
  isAlmost,
  reviewKindForLevel,
  createLearnSession,
  createReviewSession,
  nextExercise,
  submitAnswer,
  createPatternSession,
  nextPatternExercise,
  submitPatternAnswer,
  isPatternSessionDone,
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

/* ===========================
 * Sprint 3: Pattern Engine & Outbox Tests (T3.8)
 * =========================== */

test("normalizeSentence and reorder accept normalized sentence and reject mismatch", () => {
  assert.equal(
    normalizeSentence("  I’d  like a coffee! "),
    "i'd like a coffee"
  );

  const items = [
    {
      id: "ex-1",
      kind: "reorder",
      slot_kind: "due",
      pattern_code: "2@1",
      intent: "state_need",
      word_id: "w1",
      reorder: {
        vi: "Tôi muốn một ly cà phê.",
        tokens: ["coffee", "a", "like", "I'd"],
        answer: "I'd like a coffee.",
      },
    },
  ];
  const session = createPatternSession(items, { uuid: () => "u-1" });
  nextPatternExercise(session);

  // Wrong order -> requeued
  const bad = submitPatternAnswer(session, ["coffee", "I'd", "like", "a"]);
  assert.equal(bad.status, "wrong");
  assert.equal(bad.requeued, true);

  // Correct after normalization (curly apostrophe, lowercase, no period)
  nextPatternExercise(session);
  const ok = submitPatternAnswer(session, "i’d like a coffee");
  assert.equal(ok.status, "correct");
  assert.equal(ok.done, true);
  assert.equal(ok.events.length, 1);
  assert.equal(ok.events[0].type, "pattern_result");
  assert.equal(ok.events[0].first_try_correct, false);
});

test("new pattern emits pattern_plant after 3 correct exercises and requeues wrong code-graded after 3 items", () => {
  const items = [
    {
      id: "n1",
      kind: "pick_intent",
      slot_kind: "new",
      pattern_code: "1@1",
      pick_intent: { context_vi: "ctx", options: [{ id: "a", en: "I need water." }], answer_id: "a" },
    },
    {
      id: "n2",
      kind: "fill_blank",
      slot_kind: "new",
      pattern_code: "1@1",
      fill_blank: { en_with_blank: "I need ___.", vi: "Tôi cần cà phê.", answer: "coffee" },
    },
    {
      id: "n3",
      kind: "reorder",
      slot_kind: "new",
      pattern_code: "1@1",
      reorder: { vi: "Tôi cần điện thoại.", tokens: ["phone", "a", "need", "I"], answer: "I need a phone." },
    },
    {
      id: "d1",
      kind: "pick_intent",
      slot_kind: "due",
      pattern_code: "2@1",
      pick_intent: { context_vi: "ctx2", options: [{ id: "b", en: "I'd like tea." }], answer_id: "b" },
    },
    {
      id: "d2",
      kind: "pick_intent",
      slot_kind: "due",
      pattern_code: "2@1",
      pick_intent: { context_vi: "ctx3", options: [{ id: "c", en: "I'd like soup." }], answer_id: "c" },
    },
  ];

  let seq = 0;
  const session = createPatternSession(items, { uuid: () => `id-${++seq}` });

  // Answer n1 wrong -> should be reinserted after 3 items (n2, n3, d1, then n1, d2)
  assert.equal(nextPatternExercise(session).id, "n1");
  const r1 = submitPatternAnswer(session, "b");
  assert.equal(r1.status, "wrong");
  assert.equal(r1.requeued, true);
  assert.deepEqual(
    session.queue.map((e) => e.item.id),
    ["n2", "n3", "d1", "n1", "d2"]
  );

  // Answer n2 with "almost" ("cofee") -> stays on n2, then correct
  assert.equal(nextPatternExercise(session).id, "n2");
  const almostRes = submitPatternAnswer(session, "cofee");
  assert.equal(almostRes.status, "almost");
  const n2Ok = submitPatternAnswer(session, "coffee");
  assert.equal(n2Ok.status, "correct");

  // Answer n3 correct
  assert.equal(nextPatternExercise(session).id, "n3");
  assert.equal(submitPatternAnswer(session, "I need a phone").status, "correct");

  // Answer d1 correct
  assert.equal(nextPatternExercise(session).id, "d1");
  const d1Res = submitPatternAnswer(session, "b");
  assert.equal(d1Res.events.length, 0);

  // Answer n1 correct -> emits pattern_plant with mistakes = 1
  assert.equal(nextPatternExercise(session).id, "n1");
  const n1Ok = submitPatternAnswer(session, "a");
  assert.equal(n1Ok.events.length, 1);
  assert.equal(n1Ok.events[0].type, "pattern_plant");
  assert.equal(n1Ok.events[0].pattern_code, "1@1");
  assert.equal(n1Ok.events[0].mistakes, 1);

  // Answer d2 correct -> emits pattern_result with first_try_correct = true
  assert.equal(nextPatternExercise(session).id, "d2");
  const d2Res = submitPatternAnswer(session, "c");
  assert.equal(d2Res.events.length, 1);
  assert.equal(d2Res.events[0].type, "pattern_result");
  assert.equal(d2Res.events[0].pattern_code, "2@1");
  assert.equal(d2Res.events[0].first_try_correct, true);
  assert.equal(isPatternSessionDone(session), true);
});

test("AI-graded wrong answer is NOT requeued and self-graded wrong emits mistake event", () => {
  const items = [
    {
      id: "a1",
      kind: "compose",
      slot_kind: "due",
      pattern_code: "12@1",
      word_id: "w9",
    },
    {
      id: "a2",
      kind: "translate",
      slot_kind: "due",
      pattern_code: "12@1",
      word_id: "w10",
    },
  ];
  let seq = 0;
  const session = createPatternSession(items, { uuid: () => `ev-${++seq}` });

  assert.equal(nextPatternExercise(session).id, "a1");
  const r1 = submitPatternAnswer(session, {
    correct: false,
    selfGraded: true,
    userText: "I didn't went there",
  });
  assert.equal(r1.status, "wrong");
  assert.equal(r1.requeued, false);
  assert.equal(r1.events.length, 1);
  assert.equal(r1.events[0].type, "mistake");
  assert.equal(r1.events[0].self_graded, true);

  assert.equal(nextPatternExercise(session).id, "a2");
  const r2 = submitPatternAnswer(session, { correct: true });
  assert.equal(r2.done, true);
  assert.equal(r2.events.length, 1);
  assert.equal(r2.events[0].type, "pattern_result");
  assert.equal(r2.events[0].first_try_correct, false);
});

test("Outbox delivers pattern_plant, pattern_result, and mistake events without duplicates after retry", async () => {
  const storage = makeMemoryStorage();
  const box = new Outbox("pattern_outbox", storage);

  box.enqueue({ type: "pattern_plant", pattern_code: "1@1", result_id: "pp-1", mistakes: 0 });
  box.enqueue({ type: "pattern_plant", pattern_code: "1@1", result_id: "pp-1", mistakes: 0 });
  box.enqueue({
    type: "pattern_result",
    pattern_code: "2@1",
    result_id: "pr-1",
    first_try_correct: true,
    resolves_mistake_ids: ["m1"],
  });
  box.enqueue({
    type: "mistake",
    pattern_code: "12@1",
    word_id: "w1",
    exercise_kind: "compose",
    user_text: "I didn't brought it",
    self_graded: true,
    result_id: "mk-1",
  });
  assert.equal(box.pendingCount(), 3);

  let failFirst = true;
  const delivered = [];
  const res = await box.flush(
    async (url, init) => {
      if (failFirst) {
        failFirst = false;
        throw new Error("render waking up");
      }
      delivered.push({ url, body: JSON.parse(init.body) });
      return { ok: true, status: 200 };
    },
    { maxRetries: 2, baseDelayMs: 1, sleep: async () => {} }
  );

  assert.equal(res.sent, 3);
  assert.equal(res.remaining, 0);
  assert.deepEqual(
    delivered.map((d) => d.url),
    ["/api/patterns/plant", "/api/patterns/result", "/api/mistakes"]
  );
  assert.deepEqual(delivered[1].body.resolves_mistake_ids, ["m1"]);
});

test("Outbox.flush sends X-Requested-With: memup header and keeps events on 401", async () => {
  const storage = makeMemoryStorage();
  const box = new Outbox("csrf_401_outbox", storage);
  box.enqueue({ type: "plant", word_id: "w1", result_id: "r-401", mistakes: 0 });

  const seenHeaders = [];
  const res = await box.flush(
    async (_url, init) => {
      seenHeaders.push(init.headers);
      return { ok: false, status: 401 };
    },
    { maxRetries: 1, baseDelayMs: 1, sleep: async () => {} }
  );

  assert.equal(res.sent, 0);
  assert.equal(res.remaining, 1);
  assert.equal(box.pendingCount(), 1);
  assert.ok(seenHeaders.length >= 1);
  assert.equal(seenHeaders[0]["X-Requested-With"], "memup");
});

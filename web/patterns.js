import {
  createPatternSession,
  nextPatternExercise,
  submitPatternAnswer,
  isPatternSessionDone,
  Outbox,
} from "./engine.js";
import { initAudio, speakSentence, markUserGesture } from "./audio.js";

const GRADE_TIMEOUT_MS = 45_000;

const outbox = new Outbox("memup_outbox_v1");
let sessionData = null;
let session = null;
let currentItem = null;
let showingIntro = false;
let lastAiGradingsLeft = null;

// UI state for active exercise
let reorderSelected = []; // indices into currentItem.reorder.tokens
let gradingInFlight = false;
let unavailableState = null; // { reference, userText }
let feedbackState = null; // { kind, correct, almost, message, corrected, explain_vi, error_tags, audioText, optionsReveal }

function $(id) {
  return document.getElementById(id);
}

function flushOutboxSafe() {
  if (outbox.pendingCount() === 0) return;
  outbox.flush((url, init) => fetch(url, init)).catch(() => {});
}

async function init() {
  renderNav("patterns");
  const statusEl = $("status-area");
  const root = $("pattern-root");
  root.innerHTML = '<div class="card"><p>Đang chuẩn bị phiên luyện mẫu câu…</p></div>';

  try {
    const [settings, stats, data] = await Promise.all([
      apiFetch("/api/settings").catch(() => null),
      apiFetch("/api/stats/today").catch(() => null),
      apiFetch("/api/patterns/session", {
        onSlow: () =>
          showBanner(
            statusEl,
            "info",
            "Đang tạo câu mẫu và khởi động máy chủ, chờ một chút nhé…"
          ),
      }),
    ]);

    showBanner(statusEl, "", "");
    if (settings) {
      initAudio({ accent: settings.accent, source: settings.audio_source });
    }
    if (stats && typeof stats.ai_gradings_left === "number") {
      lastAiGradingsLeft = stats.ai_gradings_left;
    }

    flushOutboxSafe();
    window.addEventListener("online", flushOutboxSafe);
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") flushOutboxSafe();
    });

    sessionData = data;
    if (!data.items || data.items.length === 0) {
      renderEmpty(data.empty_reason);
      return;
    }

    session = createPatternSession(data.items);
    showingIntro = Boolean(data.new_pattern);
    if (showingIntro) {
      renderIntro(data.new_pattern);
    } else {
      advanceToNext();
    }
  } catch (err) {
    showBanner(statusEl, "error", err.message || "Không tải được phiên mẫu câu.", init);
    root.innerHTML = "";
  }
}

function renderEmpty(reason) {
  const root = $("pattern-root");
  root.innerHTML = `
    <div class="card">
      <h2 class="section-title">Chưa có bài luyện mẫu câu</h2>
      <p class="muted">${escapeHtml(
        reason || "Hãy trồng thêm từ ở F1 để mở mẫu câu đầu tiên nhé."
      )}</p>
      <div class="btn-row" style="margin-top:16px">
        <a class="btn btn-primary" href="/learn.html">Học từ mới (F1)</a>
        <a class="btn btn-secondary" href="/intents.html">Xem thư viện ý định</a>
        <a class="btn btn-secondary" href="/">Về trang chủ</a>
      </div>
    </div>
  `;
}

function renderIntro(intro) {
  const root = $("pattern-root");
  const { pattern, intent, siblings = [], intro_words = [] } = intro;
  const regBadge =
    pattern.register === "polite"
      ? '<span class="badge badge-gold">Lịch sự</span>'
      : "";

  root.innerHTML = `
    <div class="card pattern-intro-card">
      <div class="eyebrow">Ý định giao tiếp</div>
      <h2 class="intent-heading">${escapeHtml(intent.name_vi)}</h2>
      <p class="intent-goal">${escapeHtml(intent.goal_vi)}</p>

      <div class="pattern-box">
        <div class="pattern-box-head">
          <span class="badge">${escapeHtml(pattern.code)}</span>
          ${regBadge}
          <strong>${escapeHtml(pattern.name_vi)}</strong>
        </div>
        <div class="pattern-structure">${escapeHtml(pattern.structure)}</div>
        ${
          pattern.note_vi
            ? `<p class="pattern-note">${escapeHtml(pattern.note_vi)}</p>`
            : ""
        }
      </div>

      ${
        siblings.length > 0
          ? `
        <div class="sibling-box">
          <div class="eyebrow">Khác biệt trong cùng ý định</div>
          ${siblings
            .map(
              (s) =>
                `<p class="sibling-item"><strong>${escapeHtml(s.code)} (${escapeHtml(
                  s.structure
                )}):</strong> ${escapeHtml(s.note_vi || s.name_vi)}</p>`
            )
            .join("")}
        </div>
      `
          : ""
      }

      <div class="examples-list">
        <div class="eyebrow">Ví dụ</div>
        ${(pattern.examples || [])
          .map(
            (ex, idx) => `
          <div class="example-row">
            <div>
              <div class="example-en">${escapeHtml(ex.en)}</div>
              <div class="example-vi muted">${escapeHtml(ex.vi)}</div>
            </div>
            <button type="button" class="btn btn-secondary btn-sm speak-btn" data-text="${escapeHtml(
              ex.en
            )}" aria-label="Nghe ví dụ ${idx + 1}">🔊 Nghe</button>
          </div>
        `
          )
          .join("")}
      </div>

      ${
        intro_words.length > 0
          ? `
        <div style="margin-top:14px">
          <div class="eyebrow">Từ đã trồng sẽ dùng với mẫu này</div>
          <div class="chip-row">
            ${intro_words
              .map(
                (w) =>
                  `<span class="chip">${escapeHtml(w.word)} <span class="muted">(${escapeHtml(
                    w.meaning_vi
                  )})</span></span>`
              )
              .join("")}
          </div>
        </div>
      `
          : ""
      }

      <div class="btn-row" style="margin-top:20px">
        <button type="button" class="btn btn-primary" id="start-pattern-btn">Bắt đầu luyện mẫu này</button>
      </div>
    </div>
  `;

  root.querySelectorAll(".speak-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      markUserGesture();
      speakSentence(btn.dataset.text);
    });
  });

  $("start-pattern-btn").addEventListener("click", () => {
    markUserGesture();
    showingIntro = false;
    advanceToNext();
  });
}

function advanceToNext() {
  feedbackState = null;
  unavailableState = null;
  gradingInFlight = false;
  reorderSelected = [];

  if (isPatternSessionDone(session)) {
    renderSummary();
    return;
  }
  currentItem = nextPatternExercise(session);
  if (!currentItem) {
    renderSummary();
    return;
  }
  renderExercise();
}

function enqueueAndFlush(events) {
  if (!events || events.length === 0) return;
  for (const ev of events) {
    outbox.enqueue(ev);
  }
  flushOutboxSafe();
}

function slotLabel(slotKind) {
  switch (slotKind) {
    case "new":
      return "Mẫu mới";
    case "mistake":
      return "Làm lại lỗi";
    case "due":
      return "Ôn tập";
    default:
      return "Luyện thêm";
  }
}

function kindLabel(kind) {
  switch (kind) {
    case "pick_intent":
      return "Chọn câu theo tình huống";
    case "fill_blank":
      return "Điền từ vào chỗ trống";
    case "reorder":
      return "Sắp xếp thành câu";
    case "translate":
      return "Dịch câu";
    case "compose":
      return "Tự đặt câu";
    default:
      return kind;
  }
}

function renderExercise() {
  const root = $("pattern-root");
  const pct =
    session.totalItems > 0
      ? Math.round((session.completedItems / session.totalItems) * 100)
      : 0;

  let bodyHtml = "";
  if (currentItem.kind === "pick_intent") {
    bodyHtml = renderPickIntentBody(currentItem);
  } else if (currentItem.kind === "fill_blank") {
    bodyHtml = renderFillBlankBody(currentItem);
  } else if (currentItem.kind === "reorder") {
    bodyHtml = renderReorderBody(currentItem);
  } else if (currentItem.kind === "translate") {
    bodyHtml = renderTranslateBody(currentItem);
  } else if (currentItem.kind === "compose") {
    bodyHtml = renderComposeBody(currentItem);
  }

  root.innerHTML = `
    <div class="progress-wrap">
      <div class="progress-meta">
        <span>${session.completedItems}/${session.totalItems} bài</span>
        <span>${escapeHtml(slotLabel(currentItem.slot_kind))} · ${escapeHtml(
    currentItem.pattern_code
  )}</span>
      </div>
      <div class="progress-bar"><div class="progress-fill" style="width:${pct}%"></div></div>
    </div>

    <div class="card exercise-card">
      <div class="eyebrow">${escapeHtml(kindLabel(currentItem.kind))}</div>
      ${bodyHtml}
      ${feedbackState ? renderFeedback(feedbackState) : ""}
    </div>
  `;

  bindExerciseHandlers();
}

function renderPickIntentBody(item) {
  const pi = item.pick_intent;
  const locked = Boolean(feedbackState);
  return `
    <p class="prompt-vi">${escapeHtml(pi.context_vi)}</p>
    <div class="options-stack">
      ${pi.options
        .map((opt) => {
          let cls = "option-btn";
          if (locked) {
            if (opt.id === pi.answer_id) cls += " is-correct";
            else if (feedbackState.chosenId === opt.id) cls += " is-wrong";
          }
          return `
            <button type="button" class="${cls}" data-opt-id="${escapeHtml(opt.id)}" ${
            locked ? "disabled" : ""
          }>
              <span class="opt-en">${escapeHtml(opt.en)}</span>
              ${
                locked
                  ? `<span class="opt-intent muted">Ý định: ${escapeHtml(
                      opt.intent_name_vi || opt.intent
                    )}</span>`
                  : ""
              }
            </button>
          `;
        })
        .join("")}
    </div>
  `;
}

function renderFillBlankBody(item) {
  const fb = item.fill_blank;
  const locked = Boolean(feedbackState && !feedbackState.almost);
  return `
    <p class="prompt-en">${escapeHtml(fb.en_with_blank)}</p>
    <p class="prompt-vi muted">${escapeHtml(fb.vi)}</p>
    <form id="fill-blank-form" class="inline-form">
      <input type="text" id="fill-blank-input" autocomplete="off" autocapitalize="none"
        placeholder="Gõ từ còn thiếu…" ${locked ? "disabled" : ""} />
      <button type="submit" class="btn btn-primary" ${locked ? "disabled" : ""}>Kiểm tra</button>
    </form>
  `;
}

function renderReorderBody(item) {
  const ro = item.reorder;
  const locked = Boolean(feedbackState);
  const selectedTokens = reorderSelected.map((idx) => ({
    idx,
    text: ro.tokens[idx],
  }));

  return `
    <p class="prompt-vi">${escapeHtml(ro.vi)}</p>
    <div class="reorder-zone" aria-label="Câu đang ghép">
      ${
        selectedTokens.length === 0
          ? '<span class="muted">Chạm các mảnh bên dưới để ghép câu…</span>'
          : selectedTokens
              .map(
                (t) =>
                  `<button type="button" class="token-chip is-selected" data-remove-idx="${
                    t.idx
                  }" ${locked ? "disabled" : ""}>${escapeHtml(t.text)}</button>`
              )
              .join("")
      }
    </div>
    <div class="token-bank">
      ${ro.tokens
        .map((tok, idx) => {
          const used = reorderSelected.includes(idx);
          return `<button type="button" class="token-chip ${
            used ? "is-used" : ""
          }" data-add-idx="${idx}" ${used || locked ? "disabled" : ""}>${escapeHtml(
            tok
          )}</button>`;
        })
        .join("")}
    </div>
    ${
      !locked
        ? `
      <div class="btn-row" style="margin-top:14px">
        <button type="button" class="btn btn-primary" id="reorder-check-btn" ${
          selectedTokens.length === 0 ? "disabled" : ""
        }>Kiểm tra</button>
        <button type="button" class="btn btn-secondary" id="reorder-clear-btn" ${
          selectedTokens.length === 0 ? "disabled" : ""
        }>Xóa hết</button>
      </div>
    `
        : ""
    }
  `;
}

function renderTranslateBody(item) {
  const tr = item.translate;
  return renderAiFormBody(
    `<p class="prompt-vi">${escapeHtml(tr.vi)}</p>
     ${
       tr.target_word
         ? `<p class="muted">Dùng từ: <strong>${escapeHtml(tr.target_word)}</strong></p>`
         : ""
     }`,
    "Dịch sang tiếng Anh…"
  );
}

function renderComposeBody(item) {
  const cp = item.compose;
  return renderAiFormBody(
    `<div class="pattern-structure">${escapeHtml(cp.structure)}</div>
     <p class="prompt-vi">${escapeHtml(cp.hint_vi)}</p>
     ${
       cp.target_word
         ? `<p class="muted">Từ mục tiêu: <strong>${escapeHtml(cp.target_word)}</strong></p>`
         : ""
     }`,
    "Viết một câu tiếng Anh của bạn…"
  );
}

function renderAiFormBody(headerHtml, placeholder) {
  const locked = Boolean(feedbackState || unavailableState || gradingInFlight);
  const savedText = unavailableState?.userText || "";
  return `
    ${headerHtml}
    <form id="ai-grade-form" style="margin-top:12px">
      <textarea id="ai-text-input" rows="3" class="text-area" placeholder="${escapeHtml(
        placeholder
      )}" ${locked ? "disabled" : ""}>${escapeHtml(savedText)}</textarea>
      ${
        !feedbackState && !unavailableState
          ? `
        <div class="btn-row" style="margin-top:10px">
          <button type="submit" class="btn btn-primary" id="ai-submit-btn" ${
            gradingInFlight ? "disabled" : ""
          }>${gradingInFlight ? "AI đang chấm…" : "Gửi chấm"}</button>
        </div>
      `
          : ""
      }
    </form>
    ${
      unavailableState
        ? `
      <div class="feedback-box is-warn" style="margin-top:14px">
        <p><strong>AI đang bận, tự đối chiếu nhé</strong></p>
        <div class="ref-box">${escapeHtml(unavailableState.reference).replace(
          /\n/g,
          "<br/>"
        )}</div>
        <div class="btn-row" style="margin-top:12px">
          <button type="button" class="btn btn-primary" id="self-correct-btn">Mình đúng</button>
          <button type="button" class="btn btn-coral" id="self-wrong-btn">Mình sai</button>
        </div>
      </div>
    `
        : ""
    }
  `;
}

function renderFeedback(fb) {
  const cls = fb.almost
    ? "is-warn"
    : fb.correct
    ? "is-correct"
    : "is-wrong";
  const tagsHtml =
    fb.error_tags && fb.error_tags.length > 0
      ? `<div class="chip-row" style="margin-top:8px">${fb.error_tags
          .map((t) => `<span class="badge badge-coral">${escapeHtml(t)}</span>`)
          .join("")}</div>`
      : "";

  return `
    <div class="feedback-box ${cls}" style="margin-top:14px">
      <div class="feedback-head">
        <strong>${escapeHtml(fb.message)}</strong>
        ${
          fb.audioText
            ? `<button type="button" class="btn btn-secondary btn-sm" id="fb-speak-btn">🔊 Nghe câu</button>`
            : ""
        }
      </div>
      ${
        fb.corrected && !fb.correct
          ? `<p class="corrected-line">Câu chuẩn: <strong>${escapeHtml(
              fb.corrected
            )}</strong></p>`
          : ""
      }
      ${fb.explain_vi ? `<p class="explain-line">${escapeHtml(fb.explain_vi)}</p>` : ""}
      ${tagsHtml}
      ${
        !fb.almost
          ? `<div class="btn-row" style="margin-top:12px"><button type="button" class="btn btn-primary" id="next-ex-btn">Tiếp tục</button></div>`
          : ""
      }
    </div>
  `;
}

function bindExerciseHandlers() {
  const root = $("pattern-root");

  // Audio button in feedback
  const speakBtn = $("fb-speak-btn");
  if (speakBtn && feedbackState?.audioText) {
    speakBtn.addEventListener("click", () => {
      markUserGesture();
      speakSentence(feedbackState.audioText);
    });
  }

  const nextBtn = $("next-ex-btn");
  if (nextBtn) {
    nextBtn.addEventListener("click", () => {
      markUserGesture();
      advanceToNext();
    });
  }

  // pick_intent
  root.querySelectorAll("[data-opt-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      markUserGesture();
      const chosenId = btn.dataset.optId;
      const res = submitPatternAnswer(session, chosenId);
      enqueueAndFlush(res.events);
      feedbackState = {
        correct: res.status === "correct",
        almost: false,
        chosenId,
        message: res.status === "correct" ? "Chính xác!" : "Chưa đúng, sẽ hỏi lại sau nhé.",
        audioText: currentItem.audio_text,
      };
      renderExercise();
    });
  });

  // fill_blank
  const fbForm = $("fill-blank-form");
  if (fbForm) {
    const input = $("fill-blank-input");
    if (input && !input.disabled) input.focus();
    fbForm.addEventListener("submit", (e) => {
      e.preventDefault();
      markUserGesture();
      const val = input ? input.value : "";
      if (!val.trim()) return;
      const res = submitPatternAnswer(session, val);
      enqueueAndFlush(res.events);
      if (res.status === "almost") {
        feedbackState = {
          correct: false,
          almost: true,
          message: "Gần đúng rồi! Kiểm tra lại chính tả và thử gõ lại nhé.",
          audioText: null,
        };
      } else if (res.status === "correct") {
        feedbackState = {
          correct: true,
          almost: false,
          message: "Chính xác!",
          audioText: currentItem.audio_text,
        };
      } else {
        feedbackState = {
          correct: false,
          almost: false,
          message: "Chưa đúng, sẽ hỏi lại sau nhé.",
          corrected: currentItem.fill_blank.answer,
          audioText: currentItem.audio_text,
        };
      }
      renderExercise();
    });
  }

  // reorder
  root.querySelectorAll("[data-add-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      markUserGesture();
      const idx = Number(btn.dataset.addIdx);
      if (!reorderSelected.includes(idx)) {
        reorderSelected.push(idx);
        renderExercise();
      }
    });
  });
  root.querySelectorAll("[data-remove-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      markUserGesture();
      const idx = Number(btn.dataset.removeIdx);
      reorderSelected = reorderSelected.filter((i) => i !== idx);
      renderExercise();
    });
  });
  const clearBtn = $("reorder-clear-btn");
  if (clearBtn) {
    clearBtn.addEventListener("click", () => {
      reorderSelected = [];
      renderExercise();
    });
  }
  const checkBtn = $("reorder-check-btn");
  if (checkBtn) {
    checkBtn.addEventListener("click", () => {
      markUserGesture();
      const tokens = reorderSelected.map((i) => currentItem.reorder.tokens[i]);
      const res = submitPatternAnswer(session, tokens);
      enqueueAndFlush(res.events);
      feedbackState = {
        correct: res.status === "correct",
        almost: false,
        message: res.status === "correct" ? "Chính xác!" : "Chưa đúng thứ tự, sẽ hỏi lại sau nhé.",
        corrected: currentItem.reorder.answer,
        audioText: currentItem.audio_text,
      };
      renderExercise();
    });
  }

  // translate & compose AI grading
  const aiForm = $("ai-grade-form");
  if (aiForm) {
    aiForm.addEventListener("submit", async (e) => {
      e.preventDefault();
      markUserGesture();
      const ta = $("ai-text-input");
      const userText = ta ? ta.value.trim() : "";
      if (userText.split(/\s+/).filter(Boolean).length < 2) {
        showBanner($("status-area"), "warn", "Hãy viết ít nhất 2 từ trước khi gửi chấm nhé.");
        return;
      }
      showBanner($("status-area"), "", "");
      await handleAiGrade(userText);
    });
  }

  const selfOk = $("self-correct-btn");
  if (selfOk && unavailableState) {
    selfOk.addEventListener("click", () => {
      markUserGesture();
      const res = submitPatternAnswer(session, {
        correct: true,
        selfGraded: true,
        userText: unavailableState.userText,
      });
      enqueueAndFlush(res.events);
      unavailableState = null;
      feedbackState = {
        correct: true,
        almost: false,
        message: "Đã ghi nhận: Bạn tự đánh giá đúng!",
        audioText: currentItem.audio_text,
      };
      renderExercise();
    });
  }

  const selfWrong = $("self-wrong-btn");
  if (selfWrong && unavailableState) {
    selfWrong.addEventListener("click", () => {
      markUserGesture();
      const res = submitPatternAnswer(session, {
        correct: false,
        selfGraded: true,
        userText: unavailableState.userText,
      });
      enqueueAndFlush(res.events);
      unavailableState = null;
      feedbackState = {
        correct: false,
        almost: false,
        message: "Đã lưu vào sổ lỗi để ôn lại vào phiên sau.",
        audioText: currentItem.audio_text,
      };
      renderExercise();
    });
  }
}

async function handleAiGrade(userText) {
  gradingInFlight = true;
  renderExercise();

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), GRADE_TIMEOUT_MS);

  const payload = {
    kind: currentItem.kind,
    pattern_code: currentItem.pattern_code,
    word_id: currentItem.word_id || null,
    user_text: userText,
    vi: currentItem.translate?.vi || null,
    reference_en: currentItem.translate?.reference_en || null,
  };

  try {
    const resp = await fetch("/api/patterns/grade", {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Accept: "application/json",
        "X-Requested-With": "memup",
      },
      credentials: "same-origin",
      body: JSON.stringify(payload),
      signal: controller.signal,
    });
    clearTimeout(timer);

    if (resp.status === 401) {
      window.location.href = "/login.html?error=expired";
      return;
    }

    if (!resp.ok) {
      throw new Error(`HTTP ${resp.status}`);
    }
    const data = await resp.json();
    gradingInFlight = false;
    if (typeof data.ai_gradings_left === "number") {
      lastAiGradingsLeft = data.ai_gradings_left;
    }

    if (data.source === "unavailable") {
      unavailableState = {
        reference: data.reference || fallbackReferenceForItem(currentItem),
        userText,
      };
      renderExercise();
      return;
    }

    const correct = Boolean(data.correct);
    const res = submitPatternAnswer(session, { correct, selfGraded: false, userText });
    enqueueAndFlush(res.events);

    feedbackState = {
      correct,
      almost: false,
      message: correct
        ? data.source === "exact"
          ? "Chính xác! (Khớp đáp án mẫu)"
          : "Chính xác!"
        : "Chưa chuẩn lắm — đã lưu vào sổ lỗi để ôn lại phiên sau.",
      corrected: data.corrected || "",
      explain_vi: data.explain_vi || "",
      error_tags: data.error_tags || [],
      audioText: data.corrected || currentItem.audio_text,
    };
    renderExercise();
  } catch {
    clearTimeout(timer);
    gradingInFlight = false;
    unavailableState = {
      reference: fallbackReferenceForItem(currentItem),
      userText,
    };
    renderExercise();
  }
}

function fallbackReferenceForItem(item) {
  if (item.translate?.reference_en) {
    return item.translate.reference_en;
  }
  if (item.compose?.examples && item.compose.examples.length > 0) {
    return item.compose.examples.map((ex) => `${ex.en} — ${ex.vi}`).join("\n");
  }
  return item.audio_text || "";
}

function renderSummary() {
  const root = $("pattern-root");
  const plantedCount = session.plantedPatterns.length;
  const reviewedCount = session.reviewedPatterns.length;
  const mistakesCount = session.newMistakesCount;
  const aiLeftText =
    lastAiGradingsLeft !== null ? String(lastAiGradingsLeft) : "—";

  root.innerHTML = `
    <div class="card">
      <h2 class="section-title">Hoàn thành phiên luyện mẫu câu!</h2>
      <div class="stats-strip" style="margin-top:12px">
        <div class="stat-pill">Mẫu mới trồng: <strong>${plantedCount}</strong></div>
        <div class="stat-pill">Mẫu đã ôn: <strong>${reviewedCount}</strong></div>
        <div class="stat-pill">Lỗi mới: <strong>${mistakesCount}</strong></div>
        <div class="stat-pill">Lượt AI còn lại: <strong>${escapeHtml(aiLeftText)}</strong></div>
      </div>
      <div class="btn-row" style="margin-top:16px">
        <a class="btn btn-primary" href="/">Về trang chủ</a>
        <a class="btn btn-secondary" href="/intents.html">Thư viện ý định</a>
        <a class="btn btn-secondary" href="/patterns.html">Luyện thêm phiên mới</a>
      </div>
    </div>
  `;
}

init();

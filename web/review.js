import {
  initAudio,
  playWord,
  waitForTtsAvailability,
  markUserGesture,
  hasUserGesture,
  getLastVoiceNotice,
} from "./audio.js";
import {
  createReviewSession,
  nextExercise,
  submitAnswer,
  Outbox,
} from "./engine.js";

const outbox = new Outbox();

let reviewData = null;
let ttsOk = true;
let session = null;
let activeExercise = null;
let awaitingContinue = false;

const root = document.getElementById("review-root");
const statusArea = document.getElementById("status-area");
const audioBanner = document.getElementById("audio-banner");

function esc(s) {
  return window.escapeHtml(s);
}

function showStatus(type, msg, retryFn) {
  window.showBanner(statusArea, type, msg, retryFn);
}

function showAudioNotice(msg) {
  if (!msg) {
    audioBanner.innerHTML = "";
    return;
  }
  window.showBanner(audioBanner, "warn", msg);
}

async function flushOutboxSafe() {
  if (outbox.pendingCount() === 0) return;
  const res = await outbox.flush(window.fetch.bind(window));
  if (res.remaining > 0) {
    showStatus(
      "warn",
      `Còn ${res.remaining} kết quả ôn tập chưa gửi được (server có thể đang ngủ). Sẽ tự thử lại.`,
      flushOutboxSafe
    );
  }
}

async function loadAndStart() {
  window.renderNav("today");
  showStatus("info", "Đang tải danh sách từ cần ôn...");
  flushOutboxSafe();

  try {
    const [settings, data] = await Promise.all([
      window.apiFetch("/api/settings"),
      window.apiFetch("/api/review/due", {
        onSlow: () =>
          showStatus("warn", "Server đang thức dậy trên Render, vui lòng chờ vài giây..."),
      }),
    ]);

    reviewData = data;
    initAudio({
      accent: settings.accent || "us",
      source: settings.audio_source || "memrise",
    });
    ttsOk = await waitForTtsAvailability();
    if (!ttsOk) {
      showAudioNotice(
        "Thiết bị không có giọng đọc tiếng Anh. Các bài nghe sẽ tự chuyển sang bài chữ."
      );
    } else {
      showAudioNotice("");
    }
    showStatus(null, "");

    if (!data.items || data.items.length === 0) {
      root.innerHTML = `
        <article class="card empty-state">
          <h2>✨ Không có từ nào cần ôn lúc này</h2>
          <p class="muted">Bạn đã hoàn thành hết các từ đến hạn. Hãy học từ mới hoặc quay lại vào ngày mai!</p>
          <div style="margin-top:18px;display:flex;gap:10px;justify-content:center;flex-wrap:wrap">
            <a class="btn btn-primary" href="/learn.html">Học từ mới</a>
            <a class="btn btn-secondary" href="/">Về trang chủ</a>
          </div>
        </article>
      `;
      return;
    }

    session = createReviewSession(data.items, { ttsAvailable: ttsOk });
    renderNextExercise();
  } catch (err) {
    showStatus("error", `Không tải được phiên ôn tập: ${err.message}`, loadAndStart);
  }
}

function kindLabel(kind) {
  switch (kind) {
    case "mc_en_vi":
      return "Chọn nghĩa tiếng Việt";
    case "mc_vi_en":
      return "Chọn từ tiếng Anh";
    case "listen_choose":
      return "Nghe và chọn từ";
    case "type_vi_en":
      return "Gõ từ tiếng Anh";
    case "listen_type":
      return "Nghe và gõ lại từ";
    default:
      return "Ôn tập";
  }
}

function renderNextExercise() {
  activeExercise = nextExercise(session);
  awaitingContinue = false;
  if (!activeExercise) {
    renderSummary();
    return;
  }

  const total = session.entries.length;
  const pct = Math.min(100, Math.round((session.completedCount / Math.max(1, total)) * 100));
  const ex = activeExercise;
  const isMc =
    ex.kind === "mc_en_vi" || ex.kind === "mc_vi_en" || ex.kind === "listen_choose";
  const isListen = ex.kind === "listen_choose" || ex.kind === "listen_type";

  const promptHtml = isListen
    ? `<div style="margin:12px 0">
        <button class="btn btn-primary" id="btn-ex-audio">🔊 Nghe từ</button>
      </div>`
    : ex.kind === "mc_en_vi"
    ? `<div style="display:flex;align-items:center;gap:12px;flex-wrap:wrap;margin:10px 0">
        <span class="intro-word-big">${esc(ex.prompt)}</span>
        <button class="btn btn-secondary btn-sm" id="btn-ex-audio">🔊 Nghe</button>
      </div>`
    : `<div class="word-meaning" style="font-size:1.3rem;margin:12px 0">${esc(ex.prompt)}</div>`;

  const bodyHtml = isMc
    ? `<div class="mc-grid" id="mc-grid">
        ${(ex.options || [])
          .map(
            (opt, idx) => `
            <button class="mc-option" data-opt-idx="${idx}" data-opt-val="${esc(opt)}">
              <span class="kbd-hint">${idx + 1}</span>
              <span>${esc(opt)}</span>
            </button>`
          )
          .join("")}
      </div>`
    : `<form class="typing-form" id="typing-form">
        <input class="typing-input" type="text" id="typing-input" autocomplete="off" autocapitalize="none" spellcheck="false" placeholder="Nhập từ tiếng Anh..." required />
        <button class="btn btn-primary" type="submit" id="typing-submit">Kiểm tra (Enter)</button>
      </form>`;

  root.innerHTML = `
    <div class="session-topbar">
      <span class="muted"><strong>${kindLabel(ex.kind)}</strong> · Cấp ${ex.level || 1} · ${session.completedCount}/${total}</span>
      <a class="btn btn-secondary btn-sm" href="/">Thoát</a>
    </div>
    <div class="progress-bar-wrap"><div class="progress-bar-fill" style="width:${pct}%"></div></div>

    <article class="card">
      ${promptHtml}
      ${bodyHtml}
      <div id="feedback-area"></div>
    </article>
  `;

  const audioBtn = document.getElementById("btn-ex-audio");
  if (audioBtn) {
    audioBtn.addEventListener("click", async () => {
      markUserGesture();
      const res = await playWord({ word: ex.word.word, audioUrl: ex.audioUrl });
      if (res === "none") showAudioNotice("Thiết bị không có giọng đọc tiếng Anh.");
      else if (getLastVoiceNotice()) showAudioNotice(getLastVoiceNotice());
    });
  }

  if (hasUserGesture() && (isListen || ex.kind === "mc_en_vi")) {
    playWord({ word: ex.word.word, audioUrl: ex.audioUrl });
  }

  if (isMc) {
    root.querySelectorAll(".mc-option").forEach((btn) => {
      btn.addEventListener("click", () => {
        markUserGesture();
        handleAnswer(btn.getAttribute("data-opt-val"), btn);
      });
    });
  } else {
    const input = document.getElementById("typing-input");
    input.focus();
    document.getElementById("typing-form").addEventListener("submit", (e) => {
      e.preventDefault();
      markUserGesture();
      handleAnswer(input.value, null);
    });
  }
}

function handleAnswer(answer, clickedBtn) {
  if (awaitingContinue || !activeExercise) return;

  const ex = activeExercise;
  const res = submitAnswer(session, answer);
  const feedbackEl = document.getElementById("feedback-area");

  if (res.almost) {
    feedbackEl.innerHTML = `
      <div class="feedback-box feedback-almost">
        <div>⚠ Gần đúng! Bạn chỉ lệch 1 ký tự — hãy thử lại một lần nữa.</div>
      </div>
    `;
    const input = document.getElementById("typing-input");
    if (input) {
      input.focus();
      input.select();
    }
    return;
  }

  if (res.event) {
    outbox.enqueue(res.event);
    flushOutboxSafe();
  }

  root.querySelectorAll(".mc-option").forEach((btn) => {
    btn.disabled = true;
    const val = btn.getAttribute("data-opt-val");
    if (val === res.correctAnswer) {
      btn.classList.add("is-correct");
    } else if (btn === clickedBtn && !res.correct) {
      btn.classList.add("is-wrong");
    }
  });
  const input = document.getElementById("typing-input");
  const submitBtn = document.getElementById("typing-submit");
  if (input) input.disabled = true;
  if (submitBtn) submitBtn.disabled = true;

  if (res.correct) {
    feedbackEl.innerHTML = `
      <div class="feedback-box feedback-ok">
        <div>✓ Chính xác!</div>
      </div>
    `;
    setTimeout(() => renderNextExercise(), 600);
  } else {
    awaitingContinue = true;
    playWord({ word: ex.word.word, audioUrl: ex.audioUrl });
    const firstEx = ex.word.examples && ex.word.examples[0];
    feedbackEl.innerHTML = `
      <div class="feedback-box feedback-wrong">
        <div>✕ Chưa đúng. Đáp án đúng: <strong>${esc(res.correctAnswer)}</strong></div>
        ${
          firstEx
            ? `<div style="font-weight:400;font-size:0.9rem">
                <div>${esc(firstEx.en)}</div>
                <div class="muted">${esc(firstEx.vi)}</div>
              </div>`
            : ""
        }
        <div>
          <button class="btn btn-primary btn-sm" id="btn-continue-next">Tiếp tục (Enter)</button>
        </div>
      </div>
    `;
    document.getElementById("btn-continue-next").addEventListener("click", () => {
      renderNextExercise();
    });
  }
}

function renderSummary() {
  const total = session.entries.length;
  const accuracyPct =
    total > 0 ? Math.round((session.firstTryCorrectCount / total) * 100) : 0;
  const remainingMore = Math.max(0, (reviewData.total_due || 0) - total);

  root.innerHTML = `
    <article class="card">
      <h2>🎯 Hoàn thành phiên ôn tập!</h2>
      <div class="home-stats-grid" style="margin-top:14px">
        <div class="home-stat-card">
          <div class="home-stat-label">Đã ôn</div>
          <div class="home-stat-value">${total}</div>
        </div>
        <div class="home-stat-card">
          <div class="home-stat-label">Đúng lần đầu</div>
          <div class="home-stat-value">${accuracyPct}%</div>
        </div>
        <div class="home-stat-card">
          <div class="home-stat-label">Số lần sai</div>
          <div class="home-stat-value">${session.totalMistakes}</div>
        </div>
      </div>
      <div style="margin-top:18px;display:flex;gap:10px;flex-wrap:wrap">
        ${
          remainingMore > 0
            ? `<button class="btn btn-primary" id="btn-review-more">Ôn tiếp (${remainingMore} từ còn đến hạn)</button>`
            : ""
        }
        <a class="btn btn-secondary" href="/">Về trang chủ</a>
      </div>
    </article>
  `;

  const moreBtn = document.getElementById("btn-review-more");
  if (moreBtn) {
    moreBtn.addEventListener("click", loadAndStart);
  }
}

document.addEventListener("keydown", (e) => {
  if (!activeExercise) return;
  if (awaitingContinue && e.key === "Enter") {
    e.preventDefault();
    renderNextExercise();
    return;
  }
  if (!awaitingContinue && ["1", "2", "3", "4"].includes(e.key)) {
    const tag = (e.target && e.target.tagName) || "";
    if (tag === "INPUT" || tag === "TEXTAREA") return;
    const idx = Number(e.key) - 1;
    const btn = root.querySelector(`.mc-option[data-opt-idx="${idx}"]`);
    if (btn && !btn.disabled) {
      e.preventDefault();
      btn.click();
    }
  }
});

loadAndStart();

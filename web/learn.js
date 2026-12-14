import {
  initAudio,
  playWord,
  speakSentence,
  waitForTtsAvailability,
  markUserGesture,
  hasUserGesture,
  getLastVoiceNotice,
} from "./audio.js";
import {
  createLearnSession,
  nextExercise,
  submitAnswer,
  meaningDisplay,
  Outbox,
} from "./engine.js";

const outbox = new Outbox();

let taxonomyLabels = {};
let learnData = null;
let ttsOk = true;
let chunkItems = [];
let introIdx = 0;
let session = null;
let activeExercise = null;
let awaitingContinue = false;

const root = document.getElementById("learn-root");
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
      `Còn ${res.remaining} kết quả chưa gửi được (server có thể đang ngủ). Sẽ tự thử lại.`,
      flushOutboxSafe
    );
  }
}

async function loadAndStart() {
  window.renderNav("today");
  showStatus("info", "Đang tải phiên học từ mới...");
  flushOutboxSafe();

  try {
    const [taxonomy, settings, data] = await Promise.all([
      window.getTaxonomy(),
      window.apiFetch("/api/settings"),
      window.apiFetch("/api/learn/today", {
        onSlow: () =>
          showStatus(
            "warn",
            "Server đang thức dậy trên Render hoặc đang bổ sung từ mới — vui lòng chờ vài giây..."
          ),
      }),
    ]);

    taxonomyLabels = window.topicLabelMap(taxonomy);
    learnData = data;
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

    prepareNextChunk();
  } catch (err) {
    showStatus("error", `Không tải được phiên học: ${err.message}`, loadAndStart);
  }
}

function prepareNextChunk() {
  const unplanted = (learnData.words || []).filter((w) => !w.progress);
  const notReadyCount = unplanted.filter((w) => !w.ready).length;
  const readyUnplanted = unplanted.filter((w) => w.ready);

  if (notReadyCount > 0) {
    showStatus(
      "warn",
      `${notReadyCount} từ chưa có nghĩa tiếng Việt — bạn có thể bấm "Bổ sung lại" trên thẻ.`
    );
  } else {
    showStatus(null, "");
  }

  if (unplanted.length === 0) {
    renderAllDone();
    return;
  }

  const chunkSize = learnData.chunk_size || 5;
  // Include unready cards for intro/enrichment, and fill up to `chunkSize` ready words for practice.
  const pickedReady = readyUnplanted.slice(0, chunkSize);
  const pickedUnready = unplanted.filter((w) => !w.ready);
  chunkItems = [...pickedReady, ...pickedUnready];
  introIdx = 0;
  session = null;
  activeExercise = null;
  awaitingContinue = false;

  renderIntroCard();
}

function renderAllDone() {
  const c = learnData.counts || { total: 0, planted: 0 };
  root.innerHTML = `
    <article class="card empty-state">
      <h2>🎉 Bạn đã hoàn thành lô từ mới hôm nay!</h2>
      <p class="muted">Đã trồng ${c.planted} / ${c.total} từ hôm nay. Các từ này sẽ xuất hiện trong phần Ôn tập vào ngày mai.</p>
      <div style="margin-top:18px;display:flex;gap:10px;justify-content:center;flex-wrap:wrap">
        <a class="btn btn-primary" href="/">Về trang chủ</a>
        <a class="btn btn-secondary" href="/review.html">Đi tới Ôn tập</a>
      </div>
    </article>
  `;
}

function renderIntroCard() {
  if (introIdx >= chunkItems.length) {
    startPracticePhase();
    return;
  }

  const item = chunkItems[introIdx];
  const w = item.word;
  const meaning = meaningDisplay(w);
  const pct = Math.round(((introIdx + 1) / chunkItems.length) * 100);

  const topicsHtml = (w.topics || [])
    .map((t) => `<span class="badge badge-topic">${esc(taxonomyLabels[t] || t)}</span>`)
    .join("");

  const examplesHtml =
    w.examples && w.examples.length
      ? `<div class="examples">
          ${w.examples
            .map(
              (ex, i) => `
              <div class="example-row">
                <div>
                  <div class="example-en">${esc(ex.en)}</div>
                  <div class="example-vi">${esc(ex.vi)}</div>
                </div>
                <button class="btn btn-secondary btn-sm" data-speak-ex="${i}" aria-label="Nghe câu ví dụ">🔊</button>
              </div>`
            )
            .join("")}
        </div>`
      : "";

  const collHtml =
    w.collocations && w.collocations.length
      ? `<div class="collocations">
          ${w.collocations.map((c) => `<span class="chip">${esc(c)}</span>`).join("")}
        </div>`
      : "";

  root.innerHTML = `
    <div class="session-topbar">
      <span class="muted"><strong>Thẻ giới thiệu</strong> · ${introIdx + 1} / ${chunkItems.length}</span>
      <a class="btn btn-secondary btn-sm" href="/">Thoát</a>
    </div>
    <div class="progress-bar-wrap"><div class="progress-bar-fill" style="width:${pct}%"></div></div>

    <article class="card">
      <div class="word-head">
        <div>
          <div class="intro-word-big">${esc(w.word)}</div>
          ${w.ipa ? `<div class="word-ipa" style="margin-left:0;margin-top:4px">${esc(w.ipa)}</div>` : ""}
        </div>
        <div class="badges">
          ${w.pos ? `<span class="badge">${esc(w.pos)}</span>` : ""}
          ${w.cefr ? `<span class="badge badge-cefr">${esc(w.cefr)}</span>` : ""}
          ${topicsHtml}
        </div>
      </div>

      <div class="audio-controls">
        ${
          w.audio_url
            ? `<button class="btn btn-primary btn-sm" id="btn-play-memrise">▶ Nghe</button>`
            : ""
        }
        <button class="btn btn-secondary btn-sm" id="btn-play-us">🇺🇸 US</button>
        <button class="btn btn-secondary btn-sm" id="btn-play-gb">🇬🇧 UK</button>
      </div>

      <div class="word-meaning">${
        meaning
          ? esc(meaning)
          : '<span class="badge badge-warn">Chưa có nghĩa tiếng Việt (chưa vào luyện tập)</span>'
      }</div>
      ${w.definition_en ? `<div class="word-def-en">${esc(w.definition_en)}</div>` : ""}
      ${examplesHtml}
      ${collHtml}

      ${
        !w.enriched || !item.ready
          ? `<div style="margin-top:12px">
              <button class="btn btn-secondary btn-sm" id="btn-reenrich">Bổ sung lại</button>
            </div>`
          : ""
      }

      <div style="margin-top:18px;display:flex;flex-wrap:wrap;gap:10px;justify-content:space-between">
        <div style="display:flex;gap:8px;flex-wrap:wrap">
          <button class="btn btn-secondary btn-sm" id="btn-known">Tôi đã biết từ này</button>
          <button class="btn btn-coral btn-sm" id="btn-skip">Bỏ qua từ này</button>
        </div>
        <button class="btn btn-primary" id="btn-next-card">
          ${introIdx + 1 === chunkItems.length ? "Bắt đầu luyện tập →" : "Tiếp →"}
        </button>
      </div>
    </article>
  `;

  const btnMemrise = document.getElementById("btn-play-memrise");
  if (btnMemrise) {
    btnMemrise.addEventListener("click", async () => {
      markUserGesture();
      const res = await playWord({ word: w.word, audioUrl: w.audio_url });
      if (res === "none") showAudioNotice("Thiết bị không có giọng đọc tiếng Anh.");
      else if (getLastVoiceNotice()) showAudioNotice(getLastVoiceNotice());
    });
  }

  document.getElementById("btn-play-us").addEventListener("click", async () => {
    markUserGesture();
    const res = await speakSentence(w.word, "us");
    if (res === "none") showAudioNotice("Thiết bị không có giọng đọc tiếng Anh.");
    else if (getLastVoiceNotice()) showAudioNotice(getLastVoiceNotice());
  });

  document.getElementById("btn-play-gb").addEventListener("click", async () => {
    markUserGesture();
    const res = await speakSentence(w.word, "gb");
    if (res === "none") showAudioNotice("Thiết bị không có giọng đọc tiếng Anh.");
    else if (getLastVoiceNotice()) showAudioNotice(getLastVoiceNotice());
  });

  root.querySelectorAll("[data-speak-ex]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      markUserGesture();
      const idx = Number(btn.getAttribute("data-speak-ex"));
      const ex = w.examples[idx];
      if (!ex) return;
      const res = await speakSentence(ex.en);
      if (res === "none") showAudioNotice("Thiết bị không có giọng đọc tiếng Anh.");
    });
  });

  const btnReenrich = document.getElementById("btn-reenrich");
  if (btnReenrich) {
    btnReenrich.addEventListener("click", async () => {
      markUserGesture();
      btnReenrich.disabled = true;
      btnReenrich.textContent = "Đang bổ sung...";
      try {
        await window.apiFetch("/api/words/enrich", {
          method: "POST",
          body: { ids: [w.id] },
        });
        await loadAndStart();
      } catch (err) {
        showStatus("error", `Không bổ sung được: ${err.message}`);
        btnReenrich.disabled = false;
        btnReenrich.textContent = "Bổ sung lại";
      }
    });
  }

  document.getElementById("btn-known").addEventListener("click", async () => {
    markUserGesture();
    try {
      await window.apiFetch(`/api/words/${encodeURIComponent(w.id)}/known`, {
        method: "POST",
      });
      learnData.words = learnData.words.filter((x) => x.word.id !== w.id);
      chunkItems.splice(introIdx, 1);
      renderIntroCard();
    } catch (err) {
      showStatus("error", `Không cập nhật được: ${err.message}`);
    }
  });

  document.getElementById("btn-skip").addEventListener("click", async () => {
    markUserGesture();
    try {
      await window.apiFetch(`/api/words/${encodeURIComponent(w.id)}`, {
        method: "PATCH",
        body: { status: "skip" },
      });
      learnData.words = learnData.words.filter((x) => x.word.id !== w.id);
      chunkItems.splice(introIdx, 1);
      renderIntroCard();
    } catch (err) {
      showStatus("error", `Không bỏ qua được: ${err.message}`);
    }
  });

  document.getElementById("btn-next-card").addEventListener("click", () => {
    markUserGesture();
    introIdx += 1;
    renderIntroCard();
  });

  if (hasUserGesture()) {
    playWord({ word: w.word, audioUrl: w.audio_url });
  }
}

function startPracticePhase() {
  const readyChunk = chunkItems.filter((it) => it.ready);
  if (readyChunk.length === 0) {
    root.innerHTML = `
      <article class="card empty-state">
        <h2>Chưa có từ sẵn sàng để luyện tập</h2>
        <p class="muted">Các từ trong nhóm chưa có nghĩa tiếng Việt. Hãy thử bổ sung lại hoặc về trang chủ.</p>
        <div style="margin-top:16px;display:flex;gap:10px;justify-content:center">
          <button class="btn btn-primary" id="btn-reload-learn">Tải lại</button>
          <a class="btn btn-secondary" href="/">Về trang chủ</a>
        </div>
      </article>
    `;
    document.getElementById("btn-reload-learn").addEventListener("click", loadAndStart);
    return;
  }

  session = createLearnSession(readyChunk, { ttsAvailable: ttsOk });
  renderNextExercise();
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
    default:
      return "Luyện tập";
  }
}

function renderNextExercise() {
  activeExercise = nextExercise(session);
  awaitingContinue = false;
  if (!activeExercise) {
    renderSummary();
    return;
  }

  const totalSteps = session.entries.length * 4;
  const completedSteps = session.entries.reduce(
    (sum, e) => sum + (e.planted ? 4 : Math.max(0, e.step - 1)),
    0
  );
  const pct = Math.min(100, Math.round((completedSteps / Math.max(1, totalSteps)) * 100));

  const ex = activeExercise;
  const isMc =
    ex.kind === "mc_en_vi" || ex.kind === "mc_vi_en" || ex.kind === "listen_choose";

  const promptHtml =
    ex.kind === "listen_choose"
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
      <span class="muted"><strong>${kindLabel(ex.kind)}</strong> · Bước ${ex.step}/4 · Đã trồng ${session.plantedCount}/${session.entries.length}</span>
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
    });
  }

  if (hasUserGesture() && (ex.kind === "listen_choose" || ex.kind === "mc_en_vi")) {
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
    // Mark word as planted locally so next chunk doesn't re-pick it.
    const found = (learnData.words || []).find((x) => x.word.id === res.event.word_id);
    if (found) {
      found.progress = { level: 1 };
    }
    flushOutboxSafe();
  }

  // Disable MC buttons or typing input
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
        <div>✓ Chính xác! ${res.event ? "🌱 Đã trồng từ này vào lịch ôn!" : ""}</div>
      </div>
    `;
    setTimeout(() => renderNextExercise(), 650);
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
  const sortedByMistakes = session.entries
    .slice()
    .sort((a, b) => b.mistakes - a.mistakes);
  const hardest = sortedByMistakes.filter((e) => e.mistakes > 0).slice(0, 3);
  const remainingReady = (learnData.words || []).filter((w) => w.ready && !w.progress);

  root.innerHTML = `
    <article class="card">
      <h2>🌱 Hoàn thành nhóm ${session.plantedCount} từ!</h2>
      <div class="home-stats-grid" style="margin-top:14px">
        <div class="home-stat-card">
          <div class="home-stat-label">Từ đã trồng</div>
          <div class="home-stat-value">${session.plantedCount}</div>
        </div>
        <div class="home-stat-card">
          <div class="home-stat-label">Số lần sai</div>
          <div class="home-stat-value">${session.totalMistakes}</div>
        </div>
      </div>
      ${
        hardest.length
          ? `<div style="margin:12px 0">
              <strong>Từ cần chú ý nhất:</strong>
              <div class="badges" style="margin-top:6px">
                ${hardest
                  .map(
                    (e) =>
                      `<span class="badge badge-warn">${esc(e.word.word)} (${e.mistakes} lần sai)</span>`
                  )
                  .join("")}
              </div>
            </div>`
          : `<p class="muted">Tuyệt vời! Bạn không sai lần nào trong nhóm này.</p>`
      }
      <div style="margin-top:18px;display:flex;gap:10px;flex-wrap:wrap">
        ${
          remainingReady.length > 0
            ? `<button class="btn btn-primary" id="btn-next-chunk">Học nhóm tiếp theo (${remainingReady.length} từ còn lại)</button>`
            : ""
        }
        <a class="btn btn-secondary" href="/">Về trang chủ</a>
      </div>
    </article>
  `;

  const nextChunkBtn = document.getElementById("btn-next-chunk");
  if (nextChunkBtn) {
    nextChunkBtn.addEventListener("click", () => {
      prepareNextChunk();
    });
  }
}

// Desktop keyboard shortcuts: 1-4 for MC options, Enter to continue after wrong feedback.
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

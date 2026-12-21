/* Shared client utilities for memup (English Daily) — vanilla JS, zero dependencies. */

let _taxonomyCache = null;

async function apiFetch(path, options = {}) {
  const slowTimer = options.onSlow
    ? setTimeout(() => options.onSlow(), 3000)
    : null;

  try {
    const method = (options.method || "GET").toUpperCase();
    const isWrite = ["POST", "PUT", "PATCH", "DELETE"].includes(method);
    const headers = Object.assign(
      { Accept: "application/json" },
      isWrite ? { "X-Requested-With": "memup" } : {},
      options.body ? { "Content-Type": "application/json" } : {},
      options.headers || {}
    );

    const resp = await fetch(path, {
      method,
      headers,
      body: options.body ? JSON.stringify(options.body) : undefined,
      credentials: "same-origin",
    });

    if (resp.status === 401) {
      window.location.href = "/login.html?error=expired";
      throw new Error("Phiên đăng nhập đã hết hạn.");
    }

    let data = null;
    const ct = resp.headers.get("content-type") || "";
    if (ct.includes("application/json")) {
      data = await resp.json();
    }

    if (!resp.ok) {
      const msg =
        (data && data.error && data.error.message) ||
        `Lỗi máy chủ (${resp.status})`;
      throw new Error(msg);
    }
    return data;
  } finally {
    if (slowTimer) clearTimeout(slowTimer);
  }
}

async function getTaxonomy() {
  if (_taxonomyCache) return _taxonomyCache;
  _taxonomyCache = await apiFetch("/api/taxonomy");
  return _taxonomyCache;
}

function topicLabelMap(taxonomy) {
  const map = {};
  (taxonomy.topics || []).forEach((t) => {
    map[t.code] = t.label_vi;
  });
  return map;
}

function escapeHtml(str) {
  return String(str ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function showBanner(el, type, message, retryFn) {
  if (!el) return;
  if (!message) {
    el.innerHTML = "";
    return;
  }
  const cls =
    type === "error"
      ? "status-error"
      : type === "warn"
      ? "status-warn"
      : "status-info";
  el.innerHTML = `
    <div class="status-banner ${cls}">
      <span>${escapeHtml(message)}</span>
      ${
        retryFn
          ? '<button class="btn btn-secondary btn-sm" id="banner-retry-btn">Thử lại</button>'
          : ""
      }
    </div>
  `;
  if (retryFn) {
    const btn = el.querySelector("#banner-retry-btn");
    if (btn) btn.addEventListener("click", retryFn);
  }
}

function renderNav(activePage) {
  const header = document.getElementById("app-nav");
  if (!header) return;
  const links = [
    { href: "/", id: "today", label: "Hôm nay" },
    { href: "/intents.html", id: "intents", label: "Ý định" },
    { href: "/words.html", id: "words", label: "Kho từ" },
    { href: "/generate.html", id: "generate", label: "Sinh từ" },
    { href: "/settings.html", id: "settings", label: "Lộ trình" },
  ];
  header.innerHTML = `
    <div class="topbar-inner">
      <a class="brand" href="/">
        <span class="brand-dot" aria-hidden="true"></span>
        <span>memup</span>
      </a>
      <nav class="nav" aria-label="Điều hướng chính">
        ${links
          .map(
            (l) =>
              `<a href="${l.href}" class="${
                l.id === activePage ? "active" : ""
              }">${l.label}</a>`
          )
          .join("")}
        <button type="button" id="nav-logout-btn" class="nav-logout">Đăng xuất</button>
      </nav>
    </div>
  `;
  const logoutBtn = header.querySelector("#nav-logout-btn");
  if (logoutBtn) {
    logoutBtn.addEventListener("click", async () => {
      logoutBtn.disabled = true;
      try {
        await apiFetch("/auth/logout", { method: "POST" });
      } catch {
        // Redirect to login even if already expired.
      }
      window.location.href = "/login.html";
    });
  }
}

/* ==================== Page: Today (index.html) ==================== */
async function initTodayPage() {
  renderNav("today");
  const banner = document.getElementById("status-area");
  const statsEl = document.getElementById("home-stats");
  const ctaReview = document.getElementById("cta-review");
  const batchWrap = document.getElementById("today-batch-wrap");
  const toggleBtn = document.getElementById("toggle-today-list");
  const toggleLabel = document.getElementById("toggle-today-label");
  const toggleArrow = document.getElementById("toggle-today-arrow");
  const listEl = document.getElementById("today-list");
  const pathEl = document.getElementById("learning-path");
  const dateEl = document.getElementById("today-date");

  if (toggleBtn) {
    toggleBtn.addEventListener("click", () => {
      const expanded = !listEl.hidden;
      listEl.hidden = expanded;
      toggleBtn.setAttribute("aria-expanded", String(!expanded));
      toggleArrow.textContent = expanded ? "▾" : "▴";
    });
  }

  async function load() {
    showBanner(banner, "info", "Đang tải dữ liệu hôm nay...");
    try {
      const [taxonomy, data, stats, intentsResp, mistakesResp] = await Promise.all([
        getTaxonomy(),
        apiFetch("/api/today/words", {
          onSlow: () =>
            showBanner(
              banner,
              "warn",
              "Server đang thức dậy trên Render hoặc đang bổ sung từ mới — vui lòng chờ vài giây..."
            ),
        }),
        apiFetch("/api/stats/today"),
        apiFetch("/api/intents").catch(() => ({ intents: [] })),
        apiFetch("/api/mistakes?resolved=false").catch(() => ({ items: [] })),
      ]);
      showBanner(banner, null, "");

      const labels = topicLabelMap(taxonomy);
      const s = data.settings || {};
      const focusText =
        s.focus_topics && s.focus_topics.length
          ? s.focus_topics.map((t) => labels[t] || t).join(", ")
          : "Tất cả chủ đề";
      pathEl.textContent = `${s.target_cefr || "A2"} · ${
        s.track || "general"
      } · ${focusText}`;
      dateEl.textContent = `Ngày ${data.date || ""} · ${
        (data.words || []).length
      } từ trong lô hôm nay`;

      // Render stats cards (streak, learned today, due now, accuracy)
      const accText =
        stats.accuracy === null || stats.accuracy === undefined
          ? "—"
          : `${Math.round(stats.accuracy * 100)}%`;
      statsEl.innerHTML = `
        <div class="home-stat-card">
          <div class="home-stat-label">Streak</div>
          <div class="home-stat-value">🔥 ${stats.streak || 0} ngày</div>
        </div>
        <div class="home-stat-card">
          <div class="home-stat-label">Hôm nay</div>
          <div class="home-stat-value">${stats.planted || 0} mới · ${stats.reviewed || 0} ôn</div>
        </div>
        <div class="home-stat-card">
          <div class="home-stat-label">Đến hạn ôn</div>
          <div class="home-stat-value">${stats.due_now || 0} <span class="muted" style="font-size:0.85rem;font-weight:600">(mai: ${stats.due_tomorrow || 0})</span></div>
        </div>
        <div class="home-stat-card">
          <div class="home-stat-label">Chính xác ôn</div>
          <div class="home-stat-value">${accText}</div>
        </div>
      `;

      // Show or hide Review CTA based on due_now
      if (ctaReview) {
        if ((stats.due_now || 0) > 0) {
          ctaReview.hidden = false;
          ctaReview.textContent = `🔁 Ôn tập (${stats.due_now} từ)`;
        } else {
          ctaReview.hidden = true;
        }
      }

      // Render F2 "Luyện mẫu câu" home card
      const patternCard = document.getElementById("pattern-home-card");
      if (patternCard) {
        const minWords = s.min_words_per_new_pattern ?? 3;
        const maxNewPerDay = s.new_patterns_per_day ?? 1;
        const plantedPatternsToday = stats.pattern_planted || 0;
        const allPatterns = (intentsResp.intents || []).flatMap((i) => i.patterns || []);
        const hasNewAvailable =
          plantedPatternsToday < maxNewPerDay &&
          allPatterns.some((p) => !p.progress && (p.available_words || 0) >= minWords);
        const patternsDue = stats.patterns_due || 0;
        const unresolvedMistakes = (mistakesResp.items || []).length;

        patternCard.hidden = false;
        patternCard.innerHTML = `
          <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap">
            <div>
              <div class="eyebrow">Feature 2 · Mẫu câu theo ý định</div>
              <h2 style="margin:2px 0 6px;font-size:1.15rem">Luyện mẫu câu</h2>
              <div class="stats-strip" style="margin-bottom:0">
                <span class="stat-pill">Đến hạn: <strong>${patternsDue}</strong></span>
                <span class="stat-pill">Mẫu mới: <strong>${hasNewAvailable ? "Có sẵn" : "Chưa có"}</strong></span>
                <span class="stat-pill">Lỗi cần sửa: <strong>${unresolvedMistakes}</strong></span>
              </div>
            </div>
            <div class="word-row-actions">
              <a class="btn btn-primary" href="/patterns.html">💬 Bắt đầu luyện</a>
              <a class="btn btn-secondary" href="/intents.html">Thư viện ý định</a>
            </div>
          </div>
        `;
      }

      // Collapsible list of today's words (collapsed by default)
      if (batchWrap) batchWrap.hidden = false;
      if (toggleLabel) {
        toggleLabel.textContent = `Xem danh sách ${(data.words || []).length} từ hôm nay`;
      }

      if (!data.words || data.words.length === 0) {
        listEl.innerHTML = `
          <div class="card empty-state">
            <p>Chưa có từ nào cho hôm nay.</p>
            <p>Hãy import từ bằng CLI hoặc sang trang <a href="/generate.html" style="text-decoration:underline;font-weight:700">Sinh từ</a>.</p>
          </div>
        `;
        return;
      }

      listEl.innerHTML = data.words
        .map((w) => renderWordCard(w, labels))
        .join("");

      listEl.querySelectorAll("[data-retry-enrich]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const id = btn.getAttribute("data-retry-enrich");
          btn.disabled = true;
          btn.textContent = "Đang bổ sung...";
          try {
            await apiFetch("/api/words/enrich", {
              method: "POST",
              body: { ids: [id] },
            });
            await load();
          } catch (err) {
            showBanner(banner, "error", `Không bổ sung được: ${err.message}`);
            btn.disabled = false;
            btn.textContent = "Thử lại";
          }
        });
      });
    } catch (err) {
      showBanner(banner, "error", `Không tải được dữ liệu: ${err.message}`, load);
    }
  }

  await load();
}

function renderWordCard(w, labels) {
  const topicsHtml = (w.topics || [])
    .map((t) => `<span class="badge badge-topic">${escapeHtml(labels[t] || t)}</span>`)
    .join("");
  const examplesHtml =
    w.examples && w.examples.length
      ? `<div class="examples">
          ${w.examples
            .map(
              (ex) => `<div>
                <div class="example-en">${escapeHtml(ex.en)}</div>
                <div class="example-vi">${escapeHtml(ex.vi)}</div>
              </div>`
            )
            .join("")}
        </div>`
      : "";
  const collHtml =
    w.collocations && w.collocations.length
      ? `<div class="collocations">
          ${w.collocations
            .map((c) => `<span class="chip">${escapeHtml(c)}</span>`)
            .join("")}
        </div>`
      : "";

  const pendingHtml = !w.enriched
    ? `<div style="margin-top:12px;display:flex;align-items:center;gap:10px;flex-wrap:wrap">
        <span class="badge badge-warn">Đang bổ sung</span>
        <button class="btn btn-secondary btn-sm" data-retry-enrich="${escapeHtml(w.id)}">Thử lại</button>
      </div>`
    : "";

  return `
    <article class="card">
      <div class="word-head">
        <div>
          <span class="word-title">${escapeHtml(w.word)}</span>
          ${w.ipa ? `<span class="word-ipa">${escapeHtml(w.ipa)}</span>` : ""}
        </div>
        <div class="badges">
          ${w.pos ? `<span class="badge">${escapeHtml(w.pos)}</span>` : ""}
          ${w.cefr ? `<span class="badge badge-cefr">${escapeHtml(w.cefr)}</span>` : ""}
          ${topicsHtml}
        </div>
      </div>
      <div class="word-meaning">${escapeHtml(w.meaning_vi || "(Chưa có nghĩa tiếng Việt)")}</div>
      ${
        w.definition_en
          ? `<div class="word-def-en">${escapeHtml(w.definition_en)}</div>`
          : ""
      }
      ${examplesHtml}
      ${collHtml}
      ${pendingHtml}
    </article>
  `;
}

/* ==================== Page: Words (words.html) ==================== */
async function initWordsPage() {
  renderNav("words");
  const banner = document.getElementById("status-area");
  const statsEl = document.getElementById("cefr-stats");
  const listEl = document.getElementById("words-list");
  const pageInfoEl = document.getElementById("page-info");
  const prevBtn = document.getElementById("prev-page");
  const nextBtn = document.getElementById("next-page");

  const fSearch = document.getElementById("f-q");
  const fSource = document.getElementById("f-source");
  const fStatus = document.getElementById("f-status");
  const fCefr = document.getElementById("f-cefr");
  const fTrack = document.getElementById("f-track");
  const fTopic = document.getElementById("f-topic");

  let page = 1;
  let total = 0;
  let pageSize = 50;
  let taxonomy = null;
  let labels = {};

  try {
    taxonomy = await getTaxonomy();
    labels = topicLabelMap(taxonomy);
    (taxonomy.cefr || []).forEach((c) => {
      fCefr.insertAdjacentHTML("beforeend", `<option value="${c}">${c}</option>`);
    });
    (taxonomy.tracks || []).forEach((t) => {
      fTrack.insertAdjacentHTML("beforeend", `<option value="${t}">${t}</option>`);
    });
    (taxonomy.topics || []).forEach((t) => {
      fTopic.insertAdjacentHTML(
        "beforeend",
        `<option value="${t.code}">${escapeHtml(t.label_vi)}</option>`
      );
    });
  } catch (err) {
    showBanner(banner, "error", `Không tải được danh mục: ${err.message}`);
  }

  async function load() {
    showBanner(banner, "info", "Đang tải kho từ...");
    const params = new URLSearchParams({ page: String(page), page_size: String(pageSize) });
    if (fSearch.value.trim()) params.set("q", fSearch.value.trim());
    if (fSource.value) params.set("source", fSource.value);
    if (fStatus.value) params.set("status", fStatus.value);
    if (fCefr.value) params.set("cefr", fCefr.value);
    if (fTrack.value) params.set("track", fTrack.value);
    if (fTopic.value) params.set("topic", fTopic.value);

    try {
      const data = await apiFetch(`/api/words?${params.toString()}`, {
        onSlow: () =>
          showBanner(banner, "warn", "Server đang thức dậy trên Render, vui lòng chờ..."),
      });
      showBanner(banner, null, "");
      total = data.total || 0;
      pageSize = data.page_size || 50;

      const stats = data.stats_by_cefr || {};
      statsEl.innerHTML = ["A1", "A2", "B1", "B2", "C1", "C2"]
        .map(
          (lvl) =>
            `<div class="stat-pill"><span>${lvl}</span><strong>${stats[lvl] || 0}</strong></div>`
        )
        .join("");

      if (!data.items || data.items.length === 0) {
        listEl.innerHTML = `<div class="empty-state">Không tìm thấy từ nào khớp bộ lọc.</div>`;
      } else {
        listEl.innerHTML = data.items
          .map((w) => {
            const nextStatus = w.status === "skip" ? "queued" : "skip";
            const toggleLabel = w.status === "skip" ? "Bật học (queued)" : "Bỏ qua (skip)";
            const cefrOpts = ["", "A1", "A2", "B1", "B2", "C1", "C2"]
              .map(
                (c) =>
                  `<option value="${c}" ${w.cefr === c ? "selected" : ""}>${c || "CEFR?"}</option>`
              )
              .join("");
            const topicText = (w.topics || [])
              .map((t) => labels[t] || t)
              .join(", ");
            const progHtml = w.progress
              ? (() => {
                  const dueDate = new Date(w.progress.due_at);
                  const isDue = dueDate <= new Date();
                  const dueLabel = isDue
                    ? "Đến hạn"
                    : dueDate.toLocaleDateString("vi-VN", {
                        timeZone: "Asia/Ho_Chi_Minh",
                      });
                  return `
                    <span class="badge badge-cefr">Cấp ${w.progress.level}</span>
                    <span class="badge ${isDue ? "badge-warn" : ""}">Ôn: ${escapeHtml(dueLabel)}</span>
                  `;
                })()
              : "";
            return `
              <div class="word-row" data-id="${escapeHtml(w.id)}">
                <div>
                  <div>
                    <strong>${escapeHtml(w.word)}</strong>
                    ${w.ipa ? `<span class="word-ipa">${escapeHtml(w.ipa)}</span>` : ""}
                  </div>
                  <div class="muted" style="font-size:0.88rem">
                    ${escapeHtml(w.meaning_vi || w.meaning_vi_ai || w.definition_en || "")}
                  </div>
                  <div class="badges" style="margin-top:6px">
                    <span class="badge">${escapeHtml(w.source)}</span>
                    <span class="badge ${w.status === "skip" ? "badge-warn" : "badge-topic"}">${escapeHtml(w.status)}</span>
                    ${progHtml}
                    ${topicText ? `<span class="badge">${escapeHtml(topicText)}</span>` : ""}
                  </div>
                </div>
                <div class="word-row-actions">
                  <select class="quick-cefr" aria-label="Sửa CEFR">${cefrOpts}</select>
                  ${
                    w.progress
                      ? `<button class="btn btn-secondary btn-sm reset-progress">Reset tiến độ</button>`
                      : ""
                  }
                  <button class="btn btn-secondary btn-sm toggle-status" data-next="${nextStatus}">
                    ${toggleLabel}
                  </button>
                </div>
              </div>
            `;
          })
          .join("");

        listEl.querySelectorAll(".reset-progress").forEach((btn) => {
          btn.addEventListener("click", async () => {
            const row = btn.closest(".word-row");
            const id = row.getAttribute("data-id");
            btn.disabled = true;
            try {
              await apiFetch(`/api/words/${encodeURIComponent(id)}/reset-progress`, {
                method: "POST",
              });
              await load();
            } catch (err) {
              showBanner(banner, "error", `Không reset được tiến độ: ${err.message}`);
              btn.disabled = false;
            }
          });
        });

        listEl.querySelectorAll(".toggle-status").forEach((btn) => {
          btn.addEventListener("click", async () => {
            const row = btn.closest(".word-row");
            const id = row.getAttribute("data-id");
            const next = btn.getAttribute("data-next");
            btn.disabled = true;
            try {
              await apiFetch(`/api/words/${encodeURIComponent(id)}`, {
                method: "PATCH",
                body: { status: next },
              });
              await load();
            } catch (err) {
              showBanner(banner, "error", `Không cập nhật được trạng thái: ${err.message}`);
              btn.disabled = false;
            }
          });
        });

        listEl.querySelectorAll(".quick-cefr").forEach((sel) => {
          sel.addEventListener("change", async () => {
            if (!sel.value) return;
            const row = sel.closest(".word-row");
            const id = row.getAttribute("data-id");
            sel.disabled = true;
            try {
              await apiFetch(`/api/words/${encodeURIComponent(id)}`, {
                method: "PATCH",
                body: { cefr: sel.value },
              });
              await load();
            } catch (err) {
              showBanner(banner, "error", `Không cập nhật được CEFR: ${err.message}`);
              sel.disabled = false;
            }
          });
        });
      }

      const maxPage = Math.max(1, Math.ceil(total / pageSize));
      pageInfoEl.textContent = `Trang ${page} / ${maxPage} (${total} từ)`;
      prevBtn.disabled = page <= 1;
      nextBtn.disabled = page >= maxPage;
    } catch (err) {
      showBanner(banner, "error", `Không tải được kho từ: ${err.message}`, load);
    }
  }

  document.getElementById("filter-form").addEventListener("submit", (e) => {
    e.preventDefault();
    page = 1;
    load();
  });

  [fSource, fStatus, fCefr, fTrack, fTopic].forEach((el) =>
    el.addEventListener("change", () => {
      page = 1;
      load();
    })
  );

  prevBtn.addEventListener("click", () => {
    if (page > 1) {
      page -= 1;
      load();
    }
  });
  nextBtn.addEventListener("click", () => {
    page += 1;
    load();
  });

  const addForm = document.getElementById("add-word-form");
  addForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    const word = document.getElementById("add-word").value.trim();
    const meaning_vi = document.getElementById("add-meaning").value.trim() || null;
    const ipa = document.getElementById("add-ipa").value.trim() || null;
    const cefr = document.getElementById("add-cefr").value || null;
    if (!word) return;
    showBanner(banner, "info", "Đang thêm từ mới...");
    try {
      await apiFetch("/api/words", {
        method: "POST",
        body: { word, meaning_vi, ipa, cefr },
      });
      addForm.reset();
      showBanner(banner, "info", `Đã thêm từ "${word}".`);
      await load();
    } catch (err) {
      showBanner(banner, "error", `Không thêm được từ: ${err.message}`);
    }
  });

  await load();
}

/* ==================== Page: Generate (generate.html) ==================== */
async function initGeneratePage() {
  renderNav("generate");
  const banner = document.getElementById("status-area");
  const gCefr = document.getElementById("g-cefr");
  const gTrack = document.getElementById("g-track");
  const gTopic = document.getElementById("g-topic");
  const gCount = document.getElementById("g-count");
  const resultsWrap = document.getElementById("gen-results-wrap");
  const resultsList = document.getElementById("gen-results-list");
  const setFocusEl = document.getElementById("g-set-focus");
  const acceptBtn = document.getElementById("accept-btn");

  let lastItems = [];

  try {
    const taxonomy = await getTaxonomy();
    (taxonomy.cefr || []).forEach((c) => {
      gCefr.insertAdjacentHTML(
        "beforeend",
        `<option value="${c}" ${c === "A2" ? "selected" : ""}>${c}</option>`
      );
    });
    (taxonomy.tracks || []).forEach((t) => {
      gTrack.insertAdjacentHTML("beforeend", `<option value="${t}">${t}</option>`);
    });
    (taxonomy.topics || []).forEach((t) => {
      gTopic.insertAdjacentHTML(
        "beforeend",
        `<option value="${t.code}">${escapeHtml(t.label_vi)}</option>`
      );
    });
  } catch (err) {
    showBanner(banner, "error", `Không tải được danh mục: ${err.message}`);
  }

  document.getElementById("generate-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const btn = document.getElementById("generate-btn");
    btn.disabled = true;
    showBanner(banner, "info", "AI đang gợi ý từ mới...");
    try {
      const data = await apiFetch("/api/generate", {
        method: "POST",
        body: {
          cefr: gCefr.value,
          track: gTrack.value,
          topic: gTopic.value,
          count: Number(gCount.value) || 10,
        },
        onSlow: () =>
          showBanner(banner, "warn", "AI đang xử lý (có thể mất 10–25 giây)..."),
      });
      lastItems = data.items || [];
      showBanner(banner, null, "");

      if (lastItems.length === 0) {
        resultsWrap.hidden = true;
        showBanner(banner, "warn", "Không có từ mới nào (có thể các từ gợi ý đã trùng kho).");
        return;
      }

      resultsWrap.hidden = false;
      resultsList.innerHTML = lastItems
        .map(
          (item, idx) => `
          <article class="card gen-item">
            <input type="checkbox" class="gen-check" data-idx="${idx}" checked />
            <div style="flex:1">
              <div class="word-head">
                <div>
                  <span class="word-title">${escapeHtml(item.word)}</span>
                  <span class="word-ipa">${escapeHtml(item.ipa)}</span>
                </div>
                <div class="badges">
                  <span class="badge">${escapeHtml(item.pos)}</span>
                  <span class="badge badge-cefr">${escapeHtml(item.cefr)}</span>
                </div>
              </div>
              <div class="word-meaning">${escapeHtml(item.meaning_vi)}</div>
              ${
                item.examples && item.examples.length
                  ? `<div class="examples">
                      ${item.examples
                        .map(
                          (ex) => `<div>
                            <div class="example-en">${escapeHtml(ex.en)}</div>
                            <div class="example-vi">${escapeHtml(ex.vi)}</div>
                          </div>`
                        )
                        .join("")}
                    </div>`
                  : ""
              }
            </div>
          </article>
        `
        )
        .join("");
    } catch (err) {
      showBanner(banner, "error", `Sinh từ thất bại: ${err.message}`);
    } finally {
      btn.disabled = false;
    }
  });

  acceptBtn.addEventListener("click", async () => {
    const selected = [];
    resultsList.querySelectorAll(".gen-check:checked").forEach((cb) => {
      const idx = Number(cb.getAttribute("data-idx"));
      if (lastItems[idx]) selected.push(lastItems[idx]);
    });
    if (selected.length === 0) {
      showBanner(banner, "warn", "Hãy chọn ít nhất 1 từ để lưu.");
      return;
    }
    acceptBtn.disabled = true;
    showBanner(banner, "info", "Đang lưu các từ đã chọn...");
    try {
      const res = await apiFetch("/api/generate/accept", {
        method: "POST",
        body: { items: selected, set_focus: setFocusEl.checked },
      });
      showBanner(
        banner,
        "info",
        `Đã lưu ${res.inserted} từ mới (bỏ qua ${res.skipped_duplicates} từ trùng).`
      );
      resultsWrap.hidden = true;
      lastItems = [];
    } catch (err) {
      showBanner(banner, "error", `Không lưu được từ: ${err.message}`);
    } finally {
      acceptBtn.disabled = false;
    }
  });
}

/* ==================== Page: Settings (settings.html) ==================== */
async function initSettingsPage() {
  renderNav("settings");
  const banner = document.getElementById("status-area");
  const sDaily = document.getElementById("s-daily");
  const sCefr = document.getElementById("s-cefr");
  const sTrack = document.getElementById("s-track");
  const sAccent = document.getElementById("s-accent");
  const sAudioSource = document.getElementById("s-audio-source");
  const sReviewCap = document.getElementById("s-review-cap");
  const sChunk = document.getElementById("s-chunk");
  const sNewPatterns = document.getElementById("s-new-patterns");
  const sPatternSession = document.getElementById("s-pattern-session");
  const sAiCap = document.getElementById("s-ai-cap");
  const sMinWords = document.getElementById("s-min-words");
  const topicsWrap = document.getElementById("s-topics");

  async function load() {
    showBanner(banner, "info", "Đang tải lộ trình học...");
    try {
      const [taxonomy, settings] = await Promise.all([
        getTaxonomy(),
        apiFetch("/api/settings", {
          onSlow: () =>
            showBanner(banner, "warn", "Server đang thức dậy trên Render, vui lòng chờ..."),
        }),
      ]);
      showBanner(banner, null, "");

      sDaily.value = settings.daily_new_words || 10;
      if (sAccent) sAccent.value = settings.accent || "us";
      if (sAudioSource) sAudioSource.value = settings.audio_source || "memrise";
      if (sReviewCap) sReviewCap.value = settings.daily_review_cap || 50;
      if (sChunk) sChunk.value = settings.session_chunk || 5;
      if (sNewPatterns) sNewPatterns.value = settings.new_patterns_per_day ?? 1;
      if (sPatternSession) sPatternSession.value = settings.pattern_session_size ?? 10;
      if (sAiCap) sAiCap.value = settings.ai_grading_daily_cap ?? 60;
      if (sMinWords) sMinWords.value = settings.min_words_per_new_pattern ?? 3;

      sCefr.innerHTML = (taxonomy.cefr || [])
        .map(
          (c) =>
            `<option value="${c}" ${c === settings.target_cefr ? "selected" : ""}>${c}</option>`
        )
        .join("");
      sTrack.innerHTML = (taxonomy.tracks || [])
        .map(
          (t) =>
            `<option value="${t}" ${t === settings.track ? "selected" : ""}>${t}</option>`
        )
        .join("");

      const focusSet = new Set(settings.focus_topics || []);
      topicsWrap.innerHTML = (taxonomy.topics || [])
        .map(
          (t) => `
          <label class="topic-toggle">
            <input type="checkbox" value="${t.code}" ${focusSet.has(t.code) ? "checked" : ""} />
            <span>${escapeHtml(t.label_vi)}</span>
          </label>
        `
        )
        .join("");
    } catch (err) {
      showBanner(banner, "error", `Không tải được cài đặt: ${err.message}`, load);
    }
  }

  document.getElementById("settings-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const btn = document.getElementById("save-settings-btn");
    btn.disabled = true;
    const focus_topics = Array.from(
      topicsWrap.querySelectorAll("input[type='checkbox']:checked")
    ).map((cb) => cb.value);

    showBanner(banner, "info", "Đang lưu lộ trình...");
    try {
      await apiFetch("/api/settings", {
        method: "PUT",
        body: {
          daily_new_words: Number(sDaily.value) || 10,
          target_cefr: sCefr.value,
          track: sTrack.value,
          focus_topics,
          accent: sAccent ? sAccent.value : "us",
          audio_source: sAudioSource ? sAudioSource.value : "memrise",
          daily_review_cap: sReviewCap ? Number(sReviewCap.value) || 50 : 50,
          session_chunk: sChunk ? Number(sChunk.value) || 5 : 5,
          new_patterns_per_day: sNewPatterns ? Number(sNewPatterns.value) : 1,
          pattern_session_size: sPatternSession ? Number(sPatternSession.value) || 10 : 10,
          ai_grading_daily_cap: sAiCap ? Number(sAiCap.value) : 60,
          min_words_per_new_pattern: sMinWords ? Number(sMinWords.value) || 3 : 3,
        },
      });
      showBanner(
        banner,
        "info",
        "Đã lưu lộ trình & cài đặt học! Thay đổi sẽ áp dụng cho phiên tiếp theo."
      );
    } catch (err) {
      showBanner(banner, "error", `Không lưu được cài đặt: ${err.message}`);
    } finally {
      btn.disabled = false;
    }
  });

  const sessionsEmailEl = document.getElementById("sessions-email");
  const sessionsStatusEl = document.getElementById("sessions-status");
  const sessionsListEl = document.getElementById("sessions-list");
  const revokeOthersBtn = document.getElementById("revoke-others-btn");

  function summarizeUserAgent(ua) {
    const s = String(ua || "").trim();
    if (!s) return "Trình duyệt không rõ";
    let browser = "Trình duyệt";
    if (/Edg\//i.test(s)) browser = "Edge";
    else if (/Chrome\//i.test(s) && !/Chromium/i.test(s)) browser = "Chrome";
    else if (/Firefox\//i.test(s)) browser = "Firefox";
    else if (/Safari\//i.test(s)) browser = "Safari";

    let os = "";
    if (/iPhone/i.test(s)) os = "iPhone";
    else if (/iPad/i.test(s)) os = "iPad";
    else if (/Android/i.test(s)) os = "Android";
    else if (/Mac OS X|Macintosh/i.test(s)) os = "macOS";
    else if (/Windows/i.test(s)) os = "Windows";
    else if (/Linux/i.test(s)) os = "Linux";

    return os ? `${browser} trên ${os}` : browser;
  }

  function formatSessionTime(iso) {
    if (!iso) return "—";
    try {
      return new Date(iso).toLocaleString("vi-VN", {
        timeZone: "Asia/Ho_Chi_Minh",
      });
    } catch {
      return String(iso);
    }
  }

  async function loadSessions() {
    if (!sessionsListEl) return;
    try {
      const [me, data] = await Promise.all([
        apiFetch("/api/me"),
        apiFetch("/api/sessions"),
      ]);
      if (sessionsEmailEl) {
        sessionsEmailEl.textContent = me.name
          ? `Tài khoản hiện tại: ${me.name} (${me.email})`
          : `Tài khoản hiện tại: ${me.email}`;
      }
      const items = data.items || [];
      const hasOthers = items.some((it) => !it.is_current);
      if (revokeOthersBtn) revokeOthersBtn.disabled = !hasOthers;

      if (items.length === 0) {
        sessionsListEl.innerHTML = `<div class="muted">Không có phiên nào đang hoạt động.</div>`;
        return;
      }

      sessionsListEl.innerHTML = items
        .map((s) => {
          const device = summarizeUserAgent(s.user_agent);
          const currentBadge = s.is_current
            ? `<span class="badge badge-cefr">Thiết bị này</span>`
            : "";
          return `
            <div class="word-row" data-session-id="${escapeHtml(s.id)}">
              <div>
                <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
                  <strong>${escapeHtml(device)}</strong>
                  ${currentBadge}
                </div>
                <div class="muted" style="font-size:0.86rem;margin-top:4px">
                  ${escapeHtml(s.email)} · IP: ${escapeHtml(s.ip || "—")} · Hoạt động gần nhất: ${escapeHtml(formatSessionTime(s.last_seen_at))}
                </div>
              </div>
              <div class="word-row-actions">
                <button type="button" class="btn btn-secondary btn-sm revoke-session-btn" data-id="${escapeHtml(s.id)}" data-current="${s.is_current ? "1" : "0"}">
                  Thu hồi
                </button>
              </div>
            </div>
          `;
        })
        .join("");

      sessionsListEl.querySelectorAll(".revoke-session-btn").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const id = btn.getAttribute("data-id");
          const isCurrent = btn.getAttribute("data-current") === "1";
          btn.disabled = true;
          showBanner(sessionsStatusEl, "info", "Đang thu hồi phiên...");
          try {
            const res = await apiFetch(
              `/api/sessions/${encodeURIComponent(id)}`,
              { method: "DELETE" }
            );
            if (isCurrent || (res && res.was_current)) {
              window.location.href = "/login.html";
              return;
            }
            showBanner(sessionsStatusEl, "info", "Đã thu hồi phiên đăng nhập.");
            await loadSessions();
          } catch (err) {
            showBanner(
              sessionsStatusEl,
              "error",
              `Không thu hồi được phiên: ${err.message}`
            );
            btn.disabled = false;
          }
        });
      });
    } catch (err) {
      showBanner(
        sessionsStatusEl,
        "error",
        `Không tải được danh sách phiên: ${err.message}`,
        loadSessions
      );
    }
  }

  if (revokeOthersBtn) {
    revokeOthersBtn.addEventListener("click", async () => {
      revokeOthersBtn.disabled = true;
      showBanner(sessionsStatusEl, "info", "Đang đăng xuất các thiết bị khác...");
      try {
        const res = await apiFetch("/api/sessions/revoke-others", {
          method: "POST",
        });
        const count = (res && res.revoked) || 0;
        showBanner(
          sessionsStatusEl,
          "info",
          count > 0
            ? `Đã đăng xuất ${count} thiết bị khác.`
            : "Không có thiết bị nào khác đang đăng nhập."
        );
        await loadSessions();
      } catch (err) {
        showBanner(
          sessionsStatusEl,
          "error",
          `Không đăng xuất được các thiết bị khác: ${err.message}`
        );
        revokeOthersBtn.disabled = false;
      }
    });
  }

  await Promise.all([load(), loadSessions()]);
}

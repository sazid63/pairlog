const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const elements = {
  dataPath: document.getElementById("dataPath"),
  statSessions: document.getElementById("statSessions"),
  statSessionsHint: document.getElementById("statSessionsHint"),
  statTime: document.getElementById("statTime"),
  statPairs: document.getElementById("statPairs"),
  sessionForm: document.getElementById("sessionForm"),
  driver: document.getElementById("driver"),
  navigator: document.getElementById("navigator"),
  peopleList: document.getElementById("peopleList"),
  swapPeople: document.getElementById("swapPeople"),
  minutes: document.getElementById("minutes"),
  date: document.getElementById("date"),
  summary: document.getElementById("summary"),
  tags: document.getElementById("tags"),
  clearTag: document.getElementById("clearTag"),
  formError: document.getElementById("formError"),
  submitButton: document.getElementById("submitButton"),
  exampleButton: document.getElementById("exampleButton"),
  cancelEdit: document.getElementById("cancelEdit"),
  formLabel: document.getElementById("formLabel"),
  formTitle: document.getElementById("formTitle"),
  filterInput: document.getElementById("filterInput"),
  clearFilter: document.getElementById("clearFilter"),
  sinceInput: document.getElementById("sinceInput"),
  untilInput: document.getElementById("untilInput"),
  clearDates: document.getElementById("clearDates"),
  sessionTable: document.getElementById("sessionTable"),
  sessionRows: document.getElementById("sessionRows"),
  emptyState: document.getElementById("emptyState"),
  emptyTitle: document.getElementById("emptyTitle"),
  emptyText: document.getElementById("emptyText"),
  logCount: document.getElementById("logCount"),
  filterNote: document.getElementById("filterNote"),
  reportPreview: document.getElementById("reportPreview"),
  copyReport: document.getElementById("copyReport"),
  refreshReport: document.getElementById("refreshReport"),
  saveReport: document.getElementById("saveReport"),
  toast: document.getElementById("toast"),
  toastText: document.getElementById("toastText"),
  toastAction: document.getElementById("toastAction"),
  logWarning: document.getElementById("logWarning"),
  logWarningTitle: document.getElementById("logWarningTitle"),
  logWarningList: document.getElementById("logWarningList"),
  importCsv: document.getElementById("importCsv"),
  showDataFile: document.getElementById("showDataFile"),
  weeklyChart: document.getElementById("weeklyChart"),
  chartTotal: document.getElementById("chartTotal"),
  timerBar: document.getElementById("timerBar"),
  timerText: document.getElementById("timerText"),
  startTimer: document.getElementById("startTimer"),
  stopTimer: document.getElementById("stopTimer"),
  discardTimer: document.getElementById("discardTimer"),
};

const state = {
  filter: "",
  since: "",
  until: "",
  tag: "",
  reportFormat: "markdown",
  sessions: [],
  toastTimer: null,
  filterTimer: null,
  pendingDelete: null,
  editing: null,
  timer: null,
  timerTick: null,
  // What Rust was last told about unsaved work in the form.
  unsaved: false,
  // Table order: null keeps the log's own order, otherwise { key, dir }.
  sort: null,
};

function localToday() {
  const now = new Date();
  const local = new Date(now.getTime() - now.getTimezoneOffset() * 60_000);
  return local.toISOString().slice(0, 10);
}

function formatDuration(totalMinutes) {
  const minutes = Number(totalMinutes) || 0;
  const hours = Math.floor(minutes / 60);
  const remainder = minutes % 60;
  if (hours === 0) return `${remainder}m`;
  if (remainder === 0) return `${hours}h`;
  return `${hours}h ${remainder}m`;
}

function plural(count, singular, pluralWord = `${singular}s`) {
  return count === 1 ? singular : pluralWord;
}

function uniquePairCount(sessions) {
  const pairs = new Set();
  for (const session of sessions) {
    const names = [session.driver.toLowerCase(), session.navigator.toLowerCase()].sort();
    pairs.add(names.join("\u0000"));
  }
  return pairs.size;
}

// Take back a session that was just added as an accidental repeat. The row's
// fields go along so a log that changed in the meantime isn't touched.
async function removeRepeat(saved) {
  try {
    await invoke("remove_session", {
      number: saved.number,
      session: sessionFields(saved),
    });
    await loadData();
    showToast("Removed the repeat.");
  } catch (error) {
    showToast(`Could not remove it: ${error}`);
  }
}

// Import: the file picker opens on the Rust side, so the page never gets
// file access. Undo puts back the log from before the import.
async function importCsv() {
  elements.importCsv.disabled = true;
  try {
    const result = await invoke("import_csv");
    if (!result) return;
    await loadData();
    const skipped = result.skipped > 0 ? `, skipped ${result.skipped} already logged` : "";
    if (result.added === 0) {
      showToast(`Nothing new in ${result.file_name}${skipped}.`);
      return;
    }
    const noun = result.added === 1 ? "session" : "sessions";
    showToast(`Imported ${result.added} ${noun} from ${result.file_name}${skipped}.`, {
      label: "Undo",
      run: undoImport,
    });
  } catch (error) {
    showLongMessage(`Could not import: ${error}`);
  } finally {
    elements.importCsv.disabled = false;
  }
}

async function undoImport() {
  try {
    await invoke("undo_last_change");
    await loadData();
    showToast("Import undone.");
  } catch (error) {
    showToast(`Could not undo: ${error}`);
  }
}

// An import error lists every bad line, which is too long for a toast, so
// it goes in the warning box above the table.
function showLongMessage(message) {
  const [first, ...rest] = message.split("\n");
  elements.logWarningTitle.textContent = first;
  elements.logWarningList.replaceChildren(
    ...rest
      .map((line) => line.trim())
      .filter(Boolean)
      .map((line) => {
        const item = document.createElement("li");
        item.textContent = line;
        return item;
      }),
  );
  elements.logWarning.hidden = false;
}

// Unsaved form: a length or summary typed but not saved, or an edit in
// progress. The names alone don't count, since they stay filled in after
// every save. Rust checks this when the window is closed.
function formHasUnsavedWork() {
  const editing = state.editing;
  if (editing) {
    return (
      elements.driver.value.trim() !== editing.driver ||
      elements.navigator.value.trim() !== editing.navigator ||
      elements.minutes.value.trim() !== String(editing.minutes) ||
      elements.date.value !== editing.date ||
      elements.summary.value.trim() !== editing.summary ||
      elements.tags.value.trim() !== (editing.tags || []).join(", ")
    );
  }
  return Boolean(elements.summary.value.trim() || elements.minutes.value.trim());
}

function syncUnsaved() {
  const unsaved = formHasUnsavedWork();
  if (unsaved === state.unsaved) return;
  state.unsaved = unsaved;
  invoke("set_unsaved", { unsaved }).catch(() => {
    // If this fails the window just closes without asking, as before.
  });
}

function handleCloseBlocked() {
  const what = state.editing ? "changes that aren't saved" : "a session that isn't saved";
  showToast(`The form has ${what}. Save it, or close anyway?`, {
    label: "Close anyway",
    run: () => invoke("close_anyway").catch((error) => showToast(`Could not close: ${error}`)),
  });
}

// Weekly chart: one bar per week, built as SVG nodes (no innerHTML, so it
// works under the app's strict content security policy).
const SVG_NS = "http://www.w3.org/2000/svg";
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

function svg(name, attributes = {}) {
  const node = document.createElementNS(SVG_NS, name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, String(value));
  return node;
}

function shortDate(isoDate) {
  const [, month, day] = isoDate.split("-").map(Number);
  return `${MONTHS[month - 1]} ${day}`;
}

function renderChart(weeks) {
  const width = 720;
  const height = 150;
  const top = 18;
  const bottom = 24;
  const gap = 10;
  const barWidth = (width - gap * (weeks.length - 1)) / Math.max(weeks.length, 1);
  const most = Math.max(...weeks.map((week) => week.minutes), 0);
  const total = weeks.reduce((sum, week) => sum + week.minutes, 0);
  const active = weeks.filter((week) => week.sessions > 0).length;

  elements.chartTotal.textContent =
    total > 0 ? `${formatDuration(total)} over ${active} of ${weeks.length} weeks` : "";

  const chart = svg("svg", {
    viewBox: `0 0 ${width} ${height}`,
    role: "img",
    "aria-label":
      total > 0
        ? `Weekly pairing time for the last ${weeks.length} weeks, ${formatDuration(total)} in total. ` +
          weeks
            .filter((week) => week.sessions > 0)
            .map((week) => `Week of ${shortDate(week.week_of)}: ${formatDuration(week.minutes)}`)
            .join(". ")
        : `No sessions in the last ${weeks.length} weeks`,
  });
  chart.append(svg("line", { x1: 0, x2: width, y1: height - bottom, y2: height - bottom, class: "chart-axis" }));

  weeks.forEach((week, index) => {
    const x = index * (barWidth + gap);
    const room = height - top - bottom;
    const barHeight = most > 0 ? Math.max((week.minutes / most) * room, week.minutes > 0 ? 3 : 0) : 0;
    const group = svg("g", { class: week.sessions > 0 ? "chart-week" : "chart-week is-empty" });
    const title = svg("title");
    title.textContent = `Week of ${shortDate(week.week_of)}: ${
      week.sessions === 0
        ? "no sessions"
        : `${week.sessions} ${week.sessions === 1 ? "session" : "sessions"}, ${formatDuration(week.minutes)}`
    }`;
    group.append(title);
    group.append(
      svg("rect", {
        x,
        y: height - bottom - barHeight,
        width: barWidth,
        height: barHeight,
        rx: 4,
        class: "chart-bar",
      }),
    );
    if (week.minutes > 0 && week.minutes === most) {
      const label = svg("text", { x: x + barWidth / 2, y: height - bottom - barHeight - 5, class: "chart-value" });
      label.textContent = formatDuration(week.minutes);
      group.append(label);
    }
    // Label every other week so the dates don't crowd.
    if ((weeks.length - 1 - index) % 2 === 0) {
      const label = svg("text", { x: x + barWidth / 2, y: height - 6, class: "chart-label" });
      label.textContent = shortDate(week.week_of);
      group.append(label);
    }
    chart.append(group);
  });
  elements.weeklyChart.replaceChildren(chart);
}

// Timer: the running timer lives next to the log, so one started with
// `pairlog start` in a terminal shows up here too.
const TIMER_IDLE_TEXT = "Pairing right now? Fill in the two names and start a timer.";

function formatClock(totalSeconds) {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  const pad = (value) => String(value).padStart(2, "0");
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(rest)}` : `${minutes}:${pad(rest)}`;
}

function renderTimer() {
  const timer = state.timer;
  window.clearInterval(state.timerTick);
  elements.timerBar.classList.toggle("is-running", Boolean(timer));
  elements.startTimer.hidden = Boolean(timer);
  elements.stopTimer.hidden = !timer;
  elements.discardTimer.hidden = !timer;
  if (!timer) {
    elements.timerText.textContent = TIMER_IDLE_TEXT;
    return;
  }
  const update = () => {
    const elapsed = Date.now() / 1000 - timer.started_at;
    elements.timerText.textContent = `${formatClock(elapsed)} running: ${timer.driver} driving, ${timer.navigator} navigating`;
  };
  update();
  state.timerTick = window.setInterval(update, 1000);
}

async function loadTimer() {
  try {
    state.timer = await invoke("timer_status");
  } catch (error) {
    state.timer = null;
    showToast(`Could not read the timer: ${error}`);
  }
  renderTimer();
}

async function startTimer() {
  clearFormError();
  const driver = elements.driver.value.trim();
  const navigatorName = elements.navigator.value.trim();
  if (!driver || !navigatorName) {
    showFormError("Fill in the driver and navigator, then start the timer.");
    return;
  }
  try {
    state.timer = await invoke("timer_start", {
      driver,
      navigator: navigatorName,
      summary: elements.summary.value.trim(),
      tags: elements.tags.value.trim(),
    });
    renderTimer();
    showToast("Timer started. Press Stop and log when you're done.");
  } catch (error) {
    showFormError(String(error));
    await loadTimer();
  }
}

async function stopTimer() {
  clearFormError();
  const summary = elements.summary.value.trim();
  if (!summary && !(state.timer && state.timer.summary)) {
    showFormError("Write what you worked on, then press Stop and log.");
    elements.summary.focus();
    return;
  }
  try {
    const saved = await invoke("timer_stop", { summary, tags: elements.tags.value.trim() });
    state.timer = null;
    renderTimer();
    elements.summary.value = "";
    elements.minutes.value = "";
    syncUnsaved();
    await loadData();
    showToast(`Logged a ${formatDuration(saved.minutes)} session.`);
  } catch (error) {
    showFormError(String(error));
    await loadTimer();
  }
}

async function discardTimer() {
  try {
    await invoke("timer_discard");
    state.timer = null;
    renderTimer();
    showToast("Timer discarded. Nothing was logged.");
  } catch (error) {
    showToast(`Could not discard the timer: ${error}`);
  }
}

// `action` is an optional { label, run } for a button inside the toast, such as
// Undo. A toast with an action stays up longer so there's time to press it.
function showToast(message, action = null) {
  window.clearTimeout(state.toastTimer);
  elements.toastText.textContent = message;
  elements.toastAction.onclick = null;
  if (action) {
    elements.toastAction.textContent = action.label;
    elements.toastAction.hidden = false;
    elements.toastAction.onclick = () => {
      hideToast();
      action.run();
    };
  } else {
    elements.toastAction.hidden = true;
  }
  elements.toast.hidden = false;
  state.toastTimer = window.setTimeout(hideToast, action ? 8000 : 2600);
}

function hideToast() {
  window.clearTimeout(state.toastTimer);
  elements.toast.hidden = true;
  elements.toastAction.onclick = null;
}

function showFormError(message) {
  elements.formError.textContent = message;
  elements.formError.hidden = false;
  markMissingFields();
}

// Mark the empty required fields so screen readers say "invalid" on them
// and the error text is read with each one.
function markMissingFields() {
  for (const field of [elements.driver, elements.navigator, elements.minutes, elements.date, elements.summary]) {
    const missing = !field.value.trim();
    field.setAttribute("aria-invalid", missing ? "true" : "false");
    if (missing) field.setAttribute("aria-describedby", "formError");
    else field.removeAttribute("aria-describedby");
  }
}

function clearFormError() {
  elements.formError.textContent = "";
  elements.formError.hidden = true;
  for (const field of [elements.driver, elements.navigator, elements.minutes, elements.date, elements.summary]) {
    field.removeAttribute("aria-invalid");
    field.removeAttribute("aria-describedby");
  }
}

function setSubmitting(isSubmitting) {
  elements.submitButton.disabled = isSubmitting;
  elements.submitButton.classList.toggle("is-loading", isSubmitting);
  const label = elements.submitButton.querySelector(".button-label");
  if (state.editing) {
    label.textContent = isSubmitting ? "Saving..." : "Save changes";
  } else {
    label.textContent = isSubmitting ? "Adding..." : "Add session";
  }
}

function startEdit(session) {
  state.editing = session;
  elements.driver.value = session.driver;
  elements.navigator.value = session.navigator;
  elements.minutes.value = String(session.minutes);
  elements.date.value = session.date;
  elements.summary.value = session.summary;
  elements.tags.value = (session.tags || []).join(", ");
  elements.formLabel.textContent = `Editing session #${session.number}`;
  elements.formTitle.textContent = "Edit a session";
  elements.exampleButton.hidden = true;
  elements.cancelEdit.hidden = false;
  clearFormError();
  setSubmitting(false);
  elements.summary.focus();
}

function stopEdit() {
  state.editing = null;
  elements.formLabel.textContent = "New entry";
  elements.formTitle.textContent = "Log a session";
  elements.exampleButton.hidden = false;
  elements.cancelEdit.hidden = true;
  elements.summary.value = "";
  elements.tags.value = "";
  elements.minutes.value = "";
  elements.date.value = localToday();
  clearFormError();
  setSubmitting(false);
  syncUnsaved();
}

function sessionFields(session) {
  return {
    date: session.date,
    driver: session.driver,
    navigator: session.navigator,
    minutes: session.minutes,
    summary: session.summary,
    tags: (session.tags || []).join(","),
  };
}

function initials(name) {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  if (parts.length === 1) return parts[0].slice(0, 1).toUpperCase();
  return `${parts[0][0]}${parts[parts.length - 1][0]}`.toUpperCase();
}

function personCell(name, className) {
  const cell = document.createElement("td");
  cell.className = className;
  const wrapper = document.createElement("span");
  wrapper.className = "person";
  const avatar = document.createElement("span");
  avatar.className = "avatar";
  avatar.setAttribute("aria-hidden", "true");
  avatar.textContent = initials(name);
  const label = document.createElement("span");
  label.textContent = name;
  wrapper.append(avatar, label);
  cell.append(wrapper);
  return cell;
}

function actionCell(session) {
  const cell = document.createElement("td");
  cell.className = "action-cell";
  const edit = document.createElement("button");
  edit.type = "button";
  edit.className = "row-action";
  edit.textContent = "Edit";
  edit.setAttribute("aria-label", `Edit session from ${session.date}: ${session.summary}`);
  edit.addEventListener("click", () => startEdit(session));
  cell.append(edit);

  const button = document.createElement("button");
  button.type = "button";
  button.className = "row-action row-delete";
  button.textContent = "Delete";
  button.dataset.label = `Delete session from ${session.date}: ${session.summary}`;
  button.setAttribute("aria-label", button.dataset.label);
  button.addEventListener("click", () => handleDelete(session, button));
  cell.append(button);
  return cell;
}

function resetPendingDelete() {
  if (!state.pendingDelete) return;
  window.clearTimeout(state.pendingDelete.timer);
  const { button } = state.pendingDelete;
  button.classList.remove("is-confirming");
  button.textContent = "Delete";
  button.setAttribute("aria-label", button.dataset.label);
  state.pendingDelete = null;
}

// Deleting takes two clicks: the first arms the button, the second deletes.
// The button disarms itself after a few seconds so a stray click is harmless.
async function handleDelete(session, button) {
  if (!state.pendingDelete || state.pendingDelete.button !== button) {
    resetPendingDelete();
    button.classList.add("is-confirming");
    button.textContent = "Confirm";
    // The visible text changed, so the spoken name has to change too, or a
    // screen reader user never hears that the next press deletes.
    button.setAttribute("aria-label", `Press again to delete the session from ${session.date}`);
    state.pendingDelete = {
      button,
      timer: window.setTimeout(resetPendingDelete, 4000),
    };
    return;
  }

  resetPendingDelete();
  button.disabled = true;
  try {
    await invoke("remove_session", {
      number: session.number,
      session: sessionFields(session),
    });
    if (state.editing && state.editing.number === session.number) stopEdit();
    await loadData();
    showToast("Session deleted.", {
      label: "Undo",
      run: () => undoDelete(session),
    });
  } catch (error) {
    button.disabled = false;
    showToast(`Could not delete: ${error}`);
    await loadData();
  }
}

async function undoDelete(session) {
  try {
    await invoke("restore_session", {
      number: session.number,
      session: sessionFields(session),
    });
    await loadData();
    showToast("Session restored.");
  } catch (error) {
    showToast(`Could not restore: ${error}`);
  }
}

function renderStats(sessions) {
  elements.statSessions.textContent = String(sessions.length);
  elements.statTime.textContent = formatDuration(
    sessions.reduce((total, session) => total + Number(session.minutes || 0), 0),
  );
  elements.statPairs.textContent = String(uniquePairCount(sessions));

  if (filterParts().length > 0) {
    elements.statSessionsHint.textContent = `Matching ${filterParts().join(", ")}`;
  } else if (sessions.length === 0) {
    elements.statSessionsHint.textContent = "No sessions yet";
  } else {
    elements.statSessionsHint.textContent = "All time";
  }
}

// Dates and lengths start with the biggest first (newest, longest); names
// start A to Z. A third click on the same column goes back to log order.
const SORT_FIRST_DIR = { date: "desc", minutes: "desc", driver: "asc", navigator: "asc" };

function compareSessions(key, left, right) {
  if (key === "minutes") return left.minutes - right.minutes;
  if (key === "date") return left.date < right.date ? -1 : left.date > right.date ? 1 : 0;
  return left[key].localeCompare(right[key], undefined, { sensitivity: "base" });
}

function sortedSessions(sessions) {
  if (!state.sort) return sessions;
  const { key, dir } = state.sort;
  const sign = dir === "asc" ? 1 : -1;
  // Ties fall back to log order, so the result is the same every time.
  return [...sessions].sort(
    (left, right) => sign * compareSessions(key, left, right) || left.number - right.number,
  );
}

function cycleSort(key) {
  const first = SORT_FIRST_DIR[key];
  const second = first === "asc" ? "desc" : "asc";
  if (!state.sort || state.sort.key !== key) {
    state.sort = { key, dir: first };
  } else if (state.sort.dir === first) {
    state.sort = { key, dir: second };
  } else {
    state.sort = null;
  }
  renderSortHeaders();
  renderTable(state.sessions);
}

function renderSortHeaders() {
  for (const header of document.querySelectorAll("th[data-sort]")) {
    const active = state.sort && state.sort.key === header.dataset.sort;
    header.setAttribute(
      "aria-sort",
      active ? (state.sort.dir === "asc" ? "ascending" : "descending") : "none",
    );
  }
}

function renderTable(unsorted) {
  const sessions = sortedSessions(unsorted);
  resetPendingDelete();
  elements.sessionRows.replaceChildren();

  const byPerson = Boolean(state.filter.trim());
  const filtered = filterParts().length > 0;
  if (sessions.length === 0) {
    elements.sessionTable.hidden = true;
    elements.emptyState.hidden = false;
    elements.emptyTitle.textContent = filtered ? "No matching sessions" : "No sessions yet";
    if (byPerson) {
      elements.emptyText.textContent = `No one matching "${state.filter.trim()}" is in the log${
        hasDateRange() ? ` ${describeDateRange()}` : " yet"
      }. Try another name or clear the filter.`;
    } else if (filtered) {
      elements.emptyText.textContent = `No sessions match ${filterParts().join(", ")}. Try a wider filter.`;
    } else {
      elements.emptyText.textContent = "Log your first pairing session and it will show up here.";
    }
  } else {
    elements.sessionTable.hidden = false;
    elements.emptyState.hidden = true;

    for (const session of sessions) {
      const row = document.createElement("tr");

      const dateCell = document.createElement("td");
      dateCell.className = "date-cell";
      dateCell.textContent = session.date;

      const minutesCell = document.createElement("td");
      minutesCell.className = "minutes-cell";
      minutesCell.textContent = String(session.minutes);

      const summaryCell = document.createElement("td");
      summaryCell.className = "summary-cell";
      summaryCell.textContent = session.summary;
      summaryCell.title = session.summary;
      for (const tag of session.tags || []) {
        const chip = document.createElement("button");
        chip.type = "button";
        chip.className = "tag-chip";
        chip.textContent = `#${tag}`;
        chip.setAttribute("aria-label", `Show only sessions tagged ${tag}`);
        chip.addEventListener("click", () => setTagFilter(tag));
        summaryCell.append(" ", chip);
      }

      row.append(
        dateCell,
        personCell(session.driver, "driver-cell"),
        personCell(session.navigator, "navigator-cell"),
        minutesCell,
        summaryCell,
        actionCell(session),
      );
      elements.sessionRows.append(row);
    }
  }

  elements.logCount.textContent = `${sessions.length} ${plural(sessions.length, "session")}`;
  elements.filterNote.hidden = !filtered;
  elements.filterNote.textContent = filtered ? `Filtered by ${filterParts().join(", ")}` : "";
}

function renderReport(markdown) {
  elements.reportPreview.textContent = markdown.trimEnd();
}

// Each active filter, described for the stats hint, empty state, and footer.
function filterParts() {
  const parts = [];
  if (state.filter.trim()) parts.push(`"${state.filter.trim()}"`);
  if (hasDateRange()) parts.push(describeDateRange());
  if (state.tag) parts.push(`#${state.tag}`);
  return parts;
}

function setTagFilter(tag) {
  state.tag = tag;
  elements.clearTag.textContent = `#${tag} \u00d7`;
  elements.clearTag.hidden = false;
  loadData();
}

function clearTagFilter() {
  state.tag = "";
  elements.clearTag.hidden = true;
  loadData();
}

function hasDateRange() {
  return Boolean(state.since || state.until);
}

function describeDateRange() {
  if (state.since && state.until) return `${state.since} to ${state.until}`;
  if (state.since) return `from ${state.since}`;
  if (state.until) return `up to ${state.until}`;
  return "";
}

// Rows in the data file that couldn't be read are skipped, not fatal. List
// them so the user knows to fix the file. Editing and deleting stay blocked
// until then, so nothing rewrites the file and loses those rows.
function renderProblems(problems) {
  elements.logWarningList.replaceChildren();
  if (!problems || problems.length === 0) {
    elements.logWarning.hidden = true;
    return;
  }
  elements.logWarningTitle.textContent =
    problems.length === 1
      ? "1 row in your data file couldn't be read and is hidden. Fix it to edit or delete sessions."
      : `${problems.length} rows in your data file couldn't be read and are hidden. Fix them to edit or delete sessions.`;
  for (const problem of problems.slice(0, 5)) {
    const item = document.createElement("li");
    item.textContent = problem;
    elements.logWarningList.append(item);
  }
  if (problems.length > 5) {
    const item = document.createElement("li");
    item.textContent = `...and ${problems.length - 5} more`;
    elements.logWarningList.append(item);
  }
  elements.logWarning.hidden = false;
}

// Fill the driver/navigator suggestions with names already in the log.
async function refreshPeople() {
  try {
    const names = await invoke("people");
    elements.peopleList.replaceChildren(
      ...names.map((name) => {
        const option = document.createElement("option");
        option.value = name;
        return option;
      }),
    );
  } catch {
    // Suggestions are a convenience; the form works without them.
  }
}

function swapPeople() {
  const driver = elements.driver.value;
  elements.driver.value = elements.navigator.value;
  elements.navigator.value = driver;
}

async function loadData() {
  const query = {
    pair: state.filter.trim() || null,
    since: state.since || null,
    until: state.until || null,
    tag: state.tag || null,
  };
  try {
    const [log, report, weeks] = await Promise.all([
      invoke("list_sessions", query),
      invoke("build_report", { ...query, format: state.reportFormat }),
      invoke("weekly_chart", query),
    ]);
    const sessions = log.sessions;
    state.sessions = sessions;
    renderProblems(log.problems);
    refreshPeople();
    renderStats(sessions);
    renderTable(sessions);
    renderChart(weeks);
    renderReport(report);
  } catch (error) {
    showToast(`Could not load sessions: ${error}`);
  }
}

async function handleSubmit(event) {
  event.preventDefault();
  clearFormError();

  const payload = {
    date: elements.date.value,
    driver: elements.driver.value.trim(),
    navigator: elements.navigator.value.trim(),
    // Sent as typed; Rust reads 45, 1h30m, 1.5h, or 1:30.
    minutes: elements.minutes.value.trim(),
    summary: elements.summary.value.trim(),
    tags: elements.tags.value.trim(),
  };

  if (
    !payload.date ||
    !payload.driver ||
    !payload.navigator ||
    !payload.summary ||
    !payload.minutes
  ) {
    showFormError("Fill in both people, the date, the length, and a short summary before adding.");
    return;
  }

  setSubmitting(true);
  try {
    if (state.editing) {
      await invoke("edit_session", {
        number: state.editing.number,
        original: sessionFields(state.editing),
        updated: payload,
      });
      stopEdit();
      await loadData();
      showToast("Session updated.");
      return;
    }

    const added = await invoke("add_session", { session: payload });
    const saved = added.session;

    // If an active filter would hide the new session, clear it so the user sees the entry.
    if (state.filter.trim()) {
      const needle = state.filter.trim().toLowerCase();
      const matches =
        saved.driver.toLowerCase().includes(needle) ||
        saved.navigator.toLowerCase().includes(needle);
      if (!matches) {
        elements.filterInput.value = "";
        state.filter = "";
        elements.clearFilter.hidden = true;
      }
    }
    if (state.tag && !(saved.tags || []).includes(state.tag)) {
      state.tag = "";
      elements.clearTag.hidden = true;
    }
    // Same for a date range that doesn't include the new session's date.
    if (
      (state.since && saved.date < state.since) ||
      (state.until && saved.date > state.until)
    ) {
      elements.sinceInput.value = "";
      elements.untilInput.value = "";
      state.since = "";
      state.until = "";
      elements.clearDates.hidden = true;
    }

    elements.summary.value = "";
    elements.minutes.value = "";
    clearFormError();
    await loadData();
    if (added.repeat_of) {
      showToast(
        `Session added. It looks like a repeat of #${added.repeat_of} (same date, pair, length, and summary).`,
        { label: "Remove it", run: () => removeRepeat(saved) },
      );
    } else {
      showToast("Session added to your log.");
    }
    elements.summary.focus();
  } catch (error) {
    showFormError(String(error));
  } finally {
    setSubmitting(false);
    syncUnsaved();
  }
}

function fillExample() {
  elements.driver.value = "Mithila Islam";
  elements.navigator.value = "Sajid Hossain";
  elements.minutes.value = "45";
  elements.date.value = localToday();
  elements.summary.value = "Built the session form and wired it to the Rust backend.";
  clearFormError();
  elements.summary.focus();
  showToast("Example filled in. Edit anything before saving.");
  syncUnsaved();
}

function handleFilterInput() {
  state.filter = elements.filterInput.value;
  elements.clearFilter.hidden = state.filter.length === 0;
  window.clearTimeout(state.filterTimer);
  state.filterTimer = window.setTimeout(() => {
    loadData();
  }, 180);
}

function clearFilter() {
  window.clearTimeout(state.filterTimer);
  elements.filterInput.value = "";
  state.filter = "";
  elements.clearFilter.hidden = true;
  loadData();
  elements.filterInput.focus();
}

function handleDateInput() {
  let since = elements.sinceInput.value;
  let until = elements.untilInput.value;
  // Keep the range the right way round if the user picks an end before the start.
  if (since && until && since > until) {
    [since, until] = [until, since];
    elements.sinceInput.value = since;
    elements.untilInput.value = until;
  }
  state.since = since;
  state.until = until;
  elements.clearDates.hidden = !hasDateRange();
  loadData();
}

function clearDates() {
  elements.sinceInput.value = "";
  elements.untilInput.value = "";
  state.since = "";
  state.until = "";
  elements.clearDates.hidden = true;
  loadData();
}

const FORMAT_NAMES = {
  markdown: "Markdown report",
  summary: "Summary report",
  csv: "CSV",
  json: "JSON",
};

function handleFormatChange(event) {
  state.reportFormat = event.target.value;
  loadData();
}

async function copyReport() {
  const text = elements.reportPreview.textContent;
  try {
    await navigator.clipboard.writeText(text);
    showToast(`${FORMAT_NAMES[state.reportFormat]} copied.`);
    return;
  } catch {
    // Fall back to a temporary textarea for webviews that restrict the clipboard API.
  }

  const helper = document.createElement("textarea");
  helper.value = text;
  helper.setAttribute("readonly", "");
  helper.style.position = "fixed";
  helper.style.opacity = "0";
  document.body.append(helper);
  helper.select();
  let copied = false;
  try {
    copied = document.execCommand("copy");
  } catch {
    copied = false;
  }
  helper.remove();
  showToast(
    copied
      ? `${FORMAT_NAMES[state.reportFormat]} copied.`
      : "Could not copy automatically. Select the report text instead.",
  );
}

// Save the report panel's text to a file. The save dialog opens on the Rust
// side, so the page never gets file access.
async function saveReport() {
  elements.saveReport.disabled = true;
  try {
    const saved = await invoke("save_report", {
      pair: state.filter.trim() || null,
      since: state.since || null,
      until: state.until || null,
      tag: state.tag || null,
      format: state.reportFormat,
    });
    if (saved) showToast(`Saved ${FORMAT_NAMES[state.reportFormat]} as ${saved}.`);
  } catch (error) {
    showToast(`Could not save: ${error}`);
  } finally {
    elements.saveReport.disabled = false;
  }
}

async function refreshReport() {
  await loadData();
  showToast("Report refreshed.");
}

function isTyping(target) {
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement ||
    (target instanceof HTMLElement && target.isContentEditable)
  );
}

// Ctrl+Enter (Cmd+Enter on macOS) saves the form from any field in it.
// "/" jumps to the person filter when you're not typing somewhere.
// Escape cancels an edit, or clears and leaves the filter.
function handleShortcut(event) {
  if (event.isComposing) return;

  if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
    if (elements.sessionForm.contains(event.target) && !elements.submitButton.disabled) {
      event.preventDefault();
      elements.sessionForm.requestSubmit(elements.submitButton);
    }
    return;
  }

  if (event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey) {
    if (!isTyping(event.target)) {
      event.preventDefault();
      elements.filterInput.focus();
      elements.filterInput.select();
    }
    return;
  }

  if (event.key === "Escape") {
    if (event.target === elements.filterInput) {
      if (elements.filterInput.value) {
        clearFilter();
      } else {
        elements.filterInput.blur();
      }
    } else if (state.editing && elements.sessionForm.contains(event.target)) {
      stopEdit();
    }
  }
}

async function init() {
  elements.date.value = localToday();

  try {
    const dataPath = await invoke("data_file");
    elements.dataPath.textContent = dataPath;
    elements.dataPath.title = dataPath;
  } catch {
    elements.dataPath.textContent = "Local data file";
  }

  elements.sessionForm.addEventListener("submit", handleSubmit);
  document.addEventListener("keydown", handleShortcut);
  if (/Mac|iPhone|iPad/.test(navigator.userAgent)) {
    for (const key of document.querySelectorAll(".shortcut-hint kbd")) {
      if (key.textContent === "Ctrl") key.textContent = "\u2318";
    }
  }
  elements.exampleButton.addEventListener("click", fillExample);
  elements.swapPeople.addEventListener("click", swapPeople);
  elements.cancelEdit.addEventListener("click", stopEdit);
  elements.filterInput.addEventListener("input", handleFilterInput);
  elements.clearFilter.addEventListener("click", clearFilter);
  elements.sinceInput.addEventListener("change", handleDateInput);
  elements.untilInput.addEventListener("change", handleDateInput);
  elements.clearDates.addEventListener("click", clearDates);
  elements.clearTag.addEventListener("click", clearTagFilter);
  elements.copyReport.addEventListener("click", copyReport);
  for (const option of document.querySelectorAll('input[name="reportFormat"]')) {
    option.addEventListener("change", handleFormatChange);
  }
  elements.refreshReport.addEventListener("click", refreshReport);
  elements.saveReport.addEventListener("click", saveReport);
  for (const header of document.querySelectorAll("th[data-sort]")) {
    header
      .querySelector(".sort-button")
      .addEventListener("click", () => cycleSort(header.dataset.sort));
  }
  elements.sessionForm.addEventListener("input", syncUnsaved);
  listen("close-blocked", handleCloseBlocked);
  // Saving, clearing, or cancelling an edit changes the form from code,
  // which fires no input event, so check again after every click too.
  document.addEventListener("click", () => window.setTimeout(syncUnsaved, 0));
    elements.importCsv.addEventListener("click", importCsv);
  elements.showDataFile.addEventListener("click", async () => {
    try {
      await invoke("show_data_file");
    } catch (error) {
      showToast(`Could not show the file: ${error}`);
    }
  });
  elements.startTimer.addEventListener("click", startTimer);
  elements.stopTimer.addEventListener("click", stopTimer);
  elements.discardTimer.addEventListener("click", discardTimer);
  // Pick up a timer started or stopped in a terminal while the window was away.
  window.addEventListener("focus", loadTimer);

  await Promise.all([loadData(), loadTimer()]);
}

init();

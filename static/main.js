// 1. global state
const dashboard = document.querySelector("#dashboard");
const sidebarToggle = document.querySelector("#sidebarToggle");
const themeToggle = document.querySelector("#themeToggle");
const themeIcon = document.querySelector("#themeIcon");
const mainContent = document.querySelector("#main-content");

let currentEventSource = null; 
let navToken = 0;

function textCell(value, className) {
  const td = document.createElement("td");
  td.textContent = value ?? "";
  if (className) td.className = className;
  return td;
}

// <td><button data-<dataKey>="value">Open</button></td>
function buttonCell(dataKey, value) {
  const td = document.createElement("td");
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = "Open";
  button.className = "project-open-button";
  button.dataset[dataKey] = value;
  td.appendChild(button);
  return td;
}

function showRow(tbody, colspan, message) {
  const tr = document.createElement("tr");
  const td = document.createElement("td");
  td.colSpan = colspan;
  td.textContent = message;
  tr.appendChild(td);
  tbody.replaceChildren(tr);
}

function closeLogStream() {
  if (currentEventSource) {
    currentEventSource.close();
    currentEventSource = null;
  }
}

// 2. load page/data 
// key: data-page, page: /static/pages/<name>.html
const pageLoaders = {
  dashboard: loadHistory,
  jobs: loadJobs,
};

// dashboard is / landing page
const pageCache = { dashboard: mainContent.innerHTML };

async function loadPage(page) {
  // A newer navigation started while fetching: drop this result
  const token = ++navToken;
  // leaving a page must not leave a stream writing into the void
  closeLogStream(); 

  let html = pageCache[page];
  if (html === undefined) {
    const response = await fetch(`/static/pages/${page}.html`);
    if (!response.ok) {
      throw new Error(`Unable to load ${page}`);
    }
    html = await response.text();
    if (token !== navToken) return;
  }

  mainContent.innerHTML = html;
  await pageLoaders[page]?.();
}

async function loadJobs() {
  // /static/pages/jobs.html, list_jobs
  const tbody = document.getElementById("jobs-table-body");
  if (!tbody) return;
  // Only show the placeholder on first load; on refresh keep the old rows
  if (!tbody.hasChildNodes()) showRow(tbody, 7, "Loading jobs...");

  try {
    const response = await fetch("/api/v1/job");
    if (!response.ok) {
      throw new Error(`HTTP error: ${response.status}`);
    }

    const jobs = await response.json();
    if (jobs.length === 0) {
      showRow(tbody, 7, "No jobs registered.");
      return;
    }

    tbody.replaceChildren(...jobs.map(jobRow));
  } catch (error) {
    console.error("Failed to load jobs:", error);
    showRow(tbody, 7, "Failed to load jobs.");
  }
}

function jobRow(job) {
  const tr = document.createElement("tr");
  const values = [
    job.name,
    job.description,
    job.registered,
    job.in_use ? "Yes" : "No",
    job.created_at,
  ];

  for (const value of values) tr.appendChild(textCell(value));
  tr.appendChild(buttonCell("openProject", job.id));   
  tr.appendChild(buttonCell("openDashboard", job.id)); 
  return tr;
}

async function loadHistory() {
  // get_history
  const tbody = document.getElementById("recent-runs-body");
  if (!tbody) return;
  if (!tbody.hasChildNodes()) showRow(tbody, 6, "Loading...");

  try {
    const response = await fetch("/api/v1/history");
    if (!response.ok) {
      throw new Error(`HTTP error: ${response.status}`);
    }

    const history = await response.json();
    const stats = history.stats;

    if (stats) {
      document.getElementById("total-jobs").textContent = stats.total_jobs ?? "—";
      document.getElementById("jobs-in-use").textContent = stats.jobs_in_use ?? "—";
      document.getElementById("runs-today").textContent = stats.runs_today ?? "—";
      document.getElementById("success-rate").textContent = stats.success_rate == null ? "—" : `${stats.success_rate}%`;
    } else {
      console.error("History response does not contain stats:", history);
    }

    if (!history.recent_runs || history.recent_runs.length === 0) {
      showRow(tbody, 6, "No job runs found.");
      return;
    }

    tbody.replaceChildren(...history.recent_runs.map(historyRow));
  } catch (error) {
    console.error("Failed to load job history:", error);
    showRow(tbody, 6, "Failed to load job history.");
  }
}

function historyRow(run) {
  const tr = document.createElement("tr");
  tr.appendChild(textCell(run.name));
  tr.appendChild(textCell(run.trigger));
  tr.appendChild(textCell(run.status, `status-${run.status}`));
  tr.appendChild(
    textCell(run.started_at ? new Date(run.started_at).toLocaleString() : "—")
  );
  tr.appendChild(
    textCell(run.duration_ms == null ? "—" : `${(run.duration_ms / 1000).toFixed(2)} s`)
  );
  tr.appendChild(buttonCell("openReport", run.id));
  return tr;
}

async function openProject(jobId) {
  await loadPage("console"); 

  // console.html is loaded dynamically
  const runButton = document.getElementById("run-job-button");
  const log = document.getElementById("job-log");
  const status = document.getElementById("run-status");
  // user navigated away meanwhile
  if (!runButton || !log || !status) return; 

  runButton.dataset.jobId = jobId;
  log.textContent = "Ready to run.";
  status.textContent = "Ready";
}

async function openDashboard(jobId) {
  // open_dashboard
  const tab = window.open("about:blank", "_blank");
  // Open the tab synchronously (inside the click) so popup blockers allow it.
  if (!tab) {
    alert("Please allow popups for FA.");
    return;
  }

  try {
    const response = await fetch(`/api/v1/job/${jobId}/dashboard`, { method: "POST", });
    if (!response.ok) {
      throw new Error(await response.text());
    }

    const result = await response.json();
    tab.location.href = result.url;
  } catch (error) {
    tab.close();
    alert(`Unable to open dashboard: ${error.message}`);
  }
}

async function startJob(jobId) {
  // SSE log, run_job, stream_logs
  closeLogStream();

  const runButton = document.getElementById("run-job-button");
  const log = document.getElementById("job-log");
  const status = document.getElementById("run-status");
  runButton.disabled = true;
  log.textContent = "";
  status.textContent = "Starting job...";

  const finish = (statusText) => {
    status.textContent = statusText;
    runButton.disabled = false;
    closeLogStream();
  };

  try {
    const response = await fetch(`/api/v1/job/${jobId}/run`, { method: "POST", });
    const result = await response.json();
    if (!response.ok) {
      throw new Error(result.error || "Unable to start job");
    }

    status.textContent = `Running (Run ID: ${result.run_id})`;
    const source = new EventSource(`/api/v1/runs/${result.run_id}/logs`);
    currentEventSource = source;

    // EventSource can report an error when the stream closes
    let stream_close = false;
    source.onmessage = (event) => {
      log.textContent += event.data + "\n";
      log.scrollTop = log.scrollHeight;
    };

    source.addEventListener("done", (event) => {
      stream_close = true;
      const labels = { success: "Success", cancelled: "Cancelled" };
      finish(labels[event.data] ?? "Failed");
    });

    source.onerror = () => {
      if (stream_close) return;
      console.error("SSE connection error:", { readyState: source.readyState, runId: result.run_id });
      finish("Log connection interrupted.");
    }
  } catch (error) {
    finish(error.message);
  }
}

// 3. dom elements
// sidebar collapsed
sidebarToggle.addEventListener("click", () => {
  dashboard.classList.toggle("collapsed");
});

// theme toggle
function applyTheme(dark) {
  document.body.classList.toggle("dark", dark);
  themeIcon.textContent = dark ? "☀️" : "🌙";
  themeIcon.classList.toggle("moon", !dark);
}

applyTheme(localStorage.getItem("theme") === "dark");

themeToggle.addEventListener("click", () => {
  const dark = !document.body.classList.contains("dark");
  applyTheme(dark);
  localStorage.setItem("theme", dark ? "dark" : "light");
});

// sidebar link
document.addEventListener("click", async (event) => {
  const link = event.target.closest(".sidebar-link");
  if (!link) return;

  // links without a partial page behave normally
  const page = link.dataset.page;
  if (!page) {
    if (link.getAttribute("href") === "#") event.preventDefault();
    return; 
  }

  event.preventDefault();
  document.querySelector(".sidebar-link.active")?.classList.remove("active");
  link.classList.add("active");

  try {
    await loadPage(page);
  } catch (error) {
    console.error("Page loading failed:", error);
    mainContent.textContent = "Unable to load page.";
  }
});

// register-job-form, register_job
document.addEventListener("submit", async (event) => {
  const form = event.target;
  if (form.id !== "register-job-form") return;
  event.preventDefault();

  const formData = new FormData(form);
  const job = {
    name: formData.get("name").trim(),
    description: formData.get("description").trim(),
    path: formData.get("path").trim(),
  };

  const button = document.getElementById("register-job-button");
  const message = document.getElementById("register-message");
  button.disabled = true;
  message.textContent = "Registering job...";

  try {
    const response = await fetch("/api/v1/job", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(job),
    });

    const result = await response.json();
    if (!response.ok) {
      throw new Error(result.error || "Registration failed");
    }

    message.textContent = "Job registered successfully.";
    form.reset();
    form.elements.namedItem("name").focus();
    await loadJobs(); 
    // refresh table last; it handles its own errors
  } catch (error) {
    message.textContent = error.message;
  } finally {
    button.disabled = false;
  }
});

// all button
document.addEventListener("click", (event) => {
  const hit = (selector) => event.target.closest(selector);
  let el;

  if (hit("#refresh-jobs-button")) {
    loadJobs();
  } else if (hit("#refresh-history-button")) {
    loadHistory();
  } else if (hit("#clear-log-button")) {
    document.getElementById("job-log").textContent = "";
  } else if ((el = hit("#run-job-button"))) {
    startJob(el.dataset.jobId);
  } else if ((el = hit("[data-open-project]"))) {
    openProject(el.dataset.openProject);
  } else if ((el = hit("[data-open-dashboard]"))) {
    openDashboard(el.dataset.openDashboard);
  } else if ((el = hit("[data-open-report]"))) {
    window.open(`/api/v1/report/${el.dataset.openReport}`, "_blank");
  }
});

// init load
loadHistory();


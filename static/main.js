// 1. functions
// /static/pages/jobs.html, list_jobs, 
async function loadJobs() {
  const tbody = document.getElementById("jobs-table-body");
  if (!tbody) return;
  tbody.innerHTML = `<tr><td colspan="7">Loading jobs...</td></tr>`;

  try {
    const response = await fetch("/api/v1/job");
    if (!response.ok) {
      throw new Error("Unable to load jobs");
    }

    const jobs = await response.json();
    if (jobs.length === 0) {
      tbody.innerHTML = `<tr><td colspan="7">No jobs registered.</td></tr>`;
      return;
    }

    tbody.replaceChildren();
    for (const job of jobs) {
      const tr = document.createElement("tr");
      const values = [
        job.name,
        job.description,
        job.registered,
        job.in_use ? "Yes" : "No",
        job.created_at
      ];

      // Db column
      for (const value of values) {
        const td = document.createElement("td");
        td.textContent = value ?? "";
        tr.appendChild(td);
      }

      // Console column
      const consoleTd = document.createElement("td");
      const consoleButton = document.createElement("button");
      consoleButton.type = "button";
      consoleButton.textContent = "Open";
      consoleButton.className = "project-open-button";
      consoleButton.dataset.openProject = job.id;
      consoleTd.appendChild(consoleButton);
      tr.appendChild(consoleTd);

      // Shiny column 
      const dashboardTd = document.createElement("td");
      const dashboardButton = document.createElement("button");
      dashboardButton.type = "button";
      dashboardButton.textContent = "Open";
      dashboardButton.className = "project-open-button";
      dashboardButton.addEventListener("click", () => openDashboard(job.id));
      dashboardTd.appendChild(dashboardButton);
      tr.appendChild(dashboardTd);

      tbody.appendChild(tr);
    }
  } catch (error) {
    tbody.innerHTML = `<tr><td colspan="7">Failed to load jobs.</td></tr>`;
    console.error(error);
    throw error;
  }
}

async function loadPage(page) {
  const response = await fetch(`/static/pages/${page}.html`);
  if (!response.ok) {
    throw new Error(`Unable to load ${page}`);
  }
  // html partial
  const html = await response.text();
  document.querySelector("#main-content").innerHTML = html;
  // load data
  if (page === "jobs") {
    await loadJobs();
  }
}

async function openProject(jobId) {
    await loadPage("console");
    // console.html is loaded dynamically
    const runButton = document.getElementById("run-job-button");
    const log = document.getElementById("job-log");
    const status = document.getElementById("run-status");
    runButton.dataset.jobId = jobId;
    log.textContent = "Ready to run.";
    status.textContent = "Ready";
}

// open_dashboard, 
async function openDashboard(jobId) {
    const tab = window.open("about:blank", "_blank");
    if (!tab) {
        alert("Please allow popups for FA.");
        return;
    }

    try {
        const response = await fetch(`/api/v1/job/${jobId}/dashboard`, {
            method: "POST"
        });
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

// get_history, 
async function loadHistory() {
    const tbody = document.getElementById("recent-runs-body");
    if (!tbody) return;
    tbody.innerHTML = `<tr> <td colspan="6">Loading...</td> </tr>`;

    try {
        const response = await fetch("/api/v1/history");
        if (!response.ok) {
            throw new Error(`HTTP error: ${response.status}`);
        }

        const history = await response.json();
        tbody.innerHTML = "";
        if (!history.recent_runs || history.recent_runs.length === 0) {
            tbody.innerHTML = `<tr> <td colspan="6">No job runs found.</td> </tr>`;
            return;
        }

        for (const run of history.recent_runs) {
            const tr = document.createElement("tr");
            // Job name
            const nameTd = document.createElement("td");
            nameTd.textContent = run.name;
            tr.appendChild(nameTd);
            // Trigger
            const triggerTd = document.createElement("td");
            triggerTd.textContent = run.trigger;
            tr.appendChild(triggerTd);
            // Status
            const statusTd = document.createElement("td");
            statusTd.textContent = run.status;
            statusTd.className = `status-${run.status}`;
            tr.appendChild(statusTd);
            // Started time
            const startedTd = document.createElement("td");
            startedTd.textContent = run.started_at ? new Date(run.started_at).toLocaleString() : "—";
            tr.appendChild(startedTd);
            // Duration
            const durationTd = document.createElement("td");
            durationTd.textContent = run.duration_ms == null ? "—" : `${(run.duration_ms / 1000).toFixed(2)} s`;
            tr.appendChild(durationTd);
            // Report
            const reportTd = document.createElement("td");
            const reportButton = document.createElement("button");
            reportButton.type = "button";
            reportButton.textContent = "Open";
            reportButton.className = "project-open-button";
            reportButton.dataset.openReport = run.id;
            reportTd.appendChild(reportButton);
            tr.appendChild(reportTd);
            // finish tbody
            tbody.appendChild(tr);
        }
    } catch (error) {
        console.error("Failed to load job history:", error);
        tbody.innerHTML = `<tr> <td colspan="6">Failed to load job history.</td> </tr>`;
    }
}

// 2. dom 
// toggle  dashboard collapsed
const dashboard = document.querySelector("#dashboard");
const sidebarToggle = document.querySelector("#sidebarToggle");

sidebarToggle.addEventListener("click", () => {
  dashboard.classList.toggle("collapsed");
});

// toggle dark theme
const themeToggle = document.querySelector("#themeToggle");
const themeIcon = document.querySelector("#themeIcon");
const mainContent = document.querySelector("#main-content");

if (localStorage.getItem("theme") === "dark") {
    document.body.classList.add("dark");
    themeIcon.textContent = "☀️";
    themeIcon.classList.add("moon");
}

themeToggle.addEventListener("click", () => {
    document.body.classList.toggle("dark");
    const dark = document.body.classList.contains("dark");
    themeIcon.textContent = dark ? "☀️" : "🌙";
    themeIcon.classList.toggle("moon", !dark);
    localStorage.setItem("theme", dark ? "dark" : "light");
});

// register-job-form, register_job, 
document.addEventListener("submit", async (event) => {
  if (event.target.id !== "register-job-form") return;
  event.preventDefault();

  const formData = new FormData(event.target);
  const job = {
    name: formData.get("name").trim(),
    description: formData.get("description").trim(),
    path: formData.get("path").trim()
  };

  const button = document.getElementById("register-job-button");
  const message = document.getElementById("register-message");
  button.disabled = true;
  message.textContent = "Registering job...";

  try {
    const response = await fetch("/api/v1/job", {
      method: "POST",
      headers: {
        "Content-Type": "application/json"
      },
      body: JSON.stringify(job)
    });

    const result = await response.json();
    if (!response.ok) {
      throw new Error(result.error || "Registration failed");
    }

    await loadJobs();
    message.textContent = "Job registered successfully.";

    form.reset();
    form.elements.namedItem("name").focus();
  } catch (error) {
    message.textContent = error.message;
  } finally {
    button.disabled = false;
  }
});

// console button,  
document.addEventListener("click", (event) => {
  const refreshButton = event.target.closest("#refresh-jobs-button");
  if (refreshButton) {
    loadJobs();
    return;
  }
  // data and dataset attr
  const consoleButton = event.target.closest("[data-open-project]");
  if (consoleButton) {
    openProject(consoleButton.dataset.openProject);
  }
});

// sidebar link
document.addEventListener("click", async (event) => {
  const link = event.target.closest(".sidebar-link");
  if (!link) return;
  const page = link.dataset.page;
  if (!page) {
    if (link.getAttribute("href") === "#") {
      event.preventDefault();
    }
    return;
  }
  // ignore links that don't have a partial page.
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

document.addEventListener("click", (event) => {
    const button = event.target.closest("[data-open-report]");
    if (!button) return;
    const runId = button.dataset.openReport;
    window.open(`/api/v1/report/${runId}`, "_blank");
});

document.addEventListener("DOMContentLoaded", async () => {
    await loadHistory();
});

document.addEventListener("click", (event) => {
    if (event.target.closest("#refresh-history-button")) {
        loadHistory();
    }
});

// 3. SSE log, run_job, stream_logs,  
let currentEventSource = null;

async function startJob(jobId) {
    if (currentEventSource) {
        currentEventSource.close();
        currentEventSource = null;
    }

    const runButton = document.getElementById("run-job-button");
    const log = document.getElementById("job-log");
    const status = document.getElementById("run-status");
    runButton.disabled = true;
    log.textContent = "";
    status.textContent = "Starting job...";

    try {
        const response = await fetch(`/api/v1/job/${jobId}/run`, {
            method: "POST"
        });
        const result = await response.json();
        if (!response.ok) {
            throw new Error(result.error || "Unable to start job");
        }

        status.textContent = `Running (Run ID: ${result.run_id})`;
        currentEventSource = new EventSource( `/api/v1/runs/${result.run_id}/logs`);
        currentEventSource.onmessage = (event) => {
            log.textContent += event.data + "\n";
            log.scrollTop = log.scrollHeight;

            if (event.data === "Job completed successfully") {
                status.textContent = "Success";
                runButton.disabled = false;
                currentEventSource.close();
            }

            if (event.data === "Job exited with an error" ||
                event.data === "Failed to execute job") {
                status.textContent = "Failed";
                runButton.disabled = false;
                currentEventSource.close();
            }
        };

        currentEventSource.onerror = () => {
            status.textContent = "Log connection interrupted.";
            currentEventSource.close();
            runButton.disabled = false;
        };
    } catch (error) {
        status.textContent = error.message;
        runButton.disabled = false;
    }
}

document.addEventListener("click", (event) => {
    if (event.target.closest("#run-job-button")) {
        const button = event.target.closest("#run-job-button");
        startJob(button.dataset.jobId);
    }
});

document.addEventListener("click", (event) => {
    if (event.target.closest("#clear-log-button")) {
        document.getElementById("job-log").textContent = "";
    }
});


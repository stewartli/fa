// 1. dom toggle
const dashboard = document.querySelector("#dashboard");
const sidebarToggle = document.querySelector("#sidebarToggle");
const themeToggle = document.querySelector("#themeToggle");
const themeIcon = document.querySelector("#themeIcon");
const mainContent = document.querySelector("#main-content");

sidebarToggle.addEventListener("click", () => {
    dashboard.classList.toggle("collapsed");
});

themeToggle.addEventListener("click", () => {
    document.body.classList.toggle("dark");
    const dark = document.body.classList.contains("dark");
    themeIcon.textContent = dark ? "☀️" : "🌙";
    themeIcon.classList.toggle("moon", !dark);
});

// 2. job form (/static/pages/jobs.html)
document.addEventListener("submit", async (event) => {
  if (event.target.id !== "register-job-form") return;
  event.preventDefault();

  const button = document.getElementById("register-job-button");
  const message = document.getElementById("register-message");

  const form = event.target;
  const formData = new FormData(form);

  const job = {
    name: formData.get("name").trim(),
    description: formData.get("description").trim(),
    path: formData.get("path").trim()
  };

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
    // form.elements.name.focus();
    form.elements.namedItem("name").focus();

  } catch (error) {
    message.textContent = error.message;
  } finally {
    button.disabled = false;
  }
});

// 3. job table (from server)
async function loadJobs() {
  const tbody = document.getElementById("jobs-table-body");
  if (!tbody) return;
  tbody.innerHTML = `<tr><td colspan="5">Loading jobs...</td></tr>`;

  try {
    const response = await fetch("/api/v1/job");
    if (!response.ok) {
      throw new Error("Unable to load jobs");
    }

    const jobs = await response.json();
    if (jobs.length === 0) {
      tbody.innerHTML = `<tr><td colspan="5">No jobs registered.</td></tr>`;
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

      for (const value of values) {
        const td = document.createElement("td");
        td.textContent = value ?? "";
        tr.appendChild(td);
      }

      // Project column
      const projectTd = document.createElement("td");
      const projectButton = document.createElement("button");
      projectButton.type = "button";
      projectButton.textContent = "Open";
      projectButton.dataset.openProject = job.id;
      projectTd.appendChild(projectButton);
      tr.appendChild(projectTd);

      // shiny column 
      const td = document.createElement("td");
      const button = document.createElement("button");
      button.textContent = "Open Dashboard";
      button.addEventListener("click", () => openDashboard(job.id));
      td.appendChild(button);
      tr.appendChild(td);

      tbody.appendChild(tr);
    }
  } catch (error) {
    tbody.innerHTML = `<tr><td colspan="6">Failed to load jobs.</td></tr>`;
    console.error(error);
    throw error;
  }
}

document.addEventListener("click", (event) => {
  const refreshButton = event.target.closest("#refresh-jobs-button");
  if (refreshButton) {
    loadJobs();
    return;
  }

  const projectButton = event.target.closest("[data-open-project]");
  if (projectButton) {
    openProject(projectButton.dataset.openProject);
  }
});

// 4. sidebar link
async function loadPage(page) {
  const response = await fetch(`/static/pages/${page}.html`);
  if (!response.ok) {
    throw new Error(`Unable to load ${page}`);
  }

  const html = await response.text();
  mainContent.innerHTML = html;

  if (page === "jobs") {
    await loadJobs();
  }
}

document.addEventListener("click", async (event) => {
  const link = event.target.closest(".sidebar-link");
  if (!link) return;
  // ignore links that don't have a partial page.
  const page = link.dataset.page;
  if (!page) {
    if (link.getAttribute("href") === "#") {
      event.preventDefault();
    }
    return;
  }

  event.preventDefault();
  document.querySelector(".sidebar-link.active") ?.classList.remove("active");
  link.classList.add("active");

  try {
    await loadPage(page);
  } catch (error) {
    console.error("Page loading failed:", error);
    mainContent.textContent = "Unable to load page.";
  }
});

// 5. SSE log 
const runButton = document.getElementById("run-job-button");
const log = document.getElementById("job-log");
const status = document.getElementById("run-status");
let currentEventSource = null;

async function openProject(jobId) {
    await loadPage("proj");
    runButton.dataset.jobId = jobId;
    log.textContent = "Ready to run.";
    status.textContent = "Ready";
}

async function startJob(jobId) {
    if (currentEventSource) {
        currentEventSource.close();
        currentEventSource = null;
    }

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

// 6. shiny app 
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

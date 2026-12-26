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

      tbody.appendChild(tr);
    }
  } catch (error) {
    tbody.innerHTML = `<tr><td colspan="5">Failed to load jobs.</td></tr>`;
    console.error(error);
    throw error;
  }
}

document.addEventListener("click", (event) => {
    if (event.target.closest("#refresh-jobs-button")) {
        loadJobs();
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

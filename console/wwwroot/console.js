// Tazuvi Console dashboard. Talks only to this server's /api.
{
  const $ = (id) => document.getElementById(id);
  let token = sessionStorage.getItem("tazuvi-token") || "";

  const api = async (path, options = {}) => {
    const response = await fetch("/api" + path, {
      ...options,
      headers: { "Content-Type": "application/json", Authorization: "Bearer " + token },
    });
    if (response.status === 401) { signOut(); throw new Error("signed out"); }
    if (!response.ok) {
      const body = await response.json().catch(() => ({}));
      throw new Error(body.error || "the console answered " + response.status);
    }
    return response.status === 204 ? null : response.json();
  };

  // Builds an element with text only: data from the server is never HTML.
  const el = (tag, text, className) => {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  };

  const statusText = { Protected: "Protected", Locked: "Locked", NeedsUpdate: "Needs an update" };

  async function refresh() {
    const [summary, devices, policy, audit] = await Promise.all([
      api("/summary"), api("/devices"), api("/policy"), api("/audit"),
    ]);
    const tiles = [
      [summary.devices, "devices"],
      [summary.protectedDevices, "protected"],
      [summary.lockedDevices, "locked"],
      [summary.needUpdate, "need an update"],
      [summary.bytesSentToTazuvi, "bytes sent to Tazuvi", "zero"],
    ];
    $("tiles").replaceChildren(...tiles.map(([n, label, cls]) => {
      const t = el("div", undefined, "tile " + (cls || ""));
      t.append(el("b", String(n)), el("span", label));
      return t;
    }));

    $("no-devices").hidden = devices.length > 0;
    $("devices").replaceChildren(...devices.map((d) => {
      const row = el("tr");
      const status = el("td"); status.append(el("span", statusText[d.status] || d.status, "pill " + d.status));
      const actions = el("td", undefined, "actions");
      const locked = d.status === "Locked";
      const lock = el("button", locked ? "Unlock" : "Lock", "small ghost");
      lock.addEventListener("click", () => act(`/devices/${encodeURIComponent(d.id)}/${locked ? "unlock" : "lock"}`, "POST"));
      const remove = el("button", "Remove", "small ghost");
      remove.addEventListener("click", () => act(`/devices/${encodeURIComponent(d.id)}`, "DELETE"));
      actions.append(lock, remove);
      row.append(el("td", d.name), el("td", d.kind), el("td", d.owner || "-"), status, el("td", d.diskEncrypted ? "Yes" : "No"), actions);
      return row;
    }));

    $("p-encryption").checked = policy.requireDiskEncryption;
    $("p-camera").checked = policy.cameraAllowed;
    $("p-mic").checked = policy.microphoneAllowed;
    $("p-apps").checked = policy.onlyReviewedApps;
    $("p-lock").value = policy.lockAfterMinutes;

    $("audit").replaceChildren(...audit.map((a) => {
      const li = el("li");
      li.append(el("time", new Date(a.time).toLocaleString()), el("span", `${a.action}: ${a.target}`));
      return li;
    }));
  }

  async function act(path, method) {
    try { await api(path, { method }); await refresh(); } catch (e) { console.warn(e); }
  }

  function signOut() {
    token = "";
    sessionStorage.removeItem("tazuvi-token");
    $("app").hidden = true; $("signout").hidden = true; $("signin").hidden = false;
  }

  async function signIn() {
    $("signin").hidden = true; $("app").hidden = false; $("signout").hidden = false;
    try { await refresh(); } catch (e) {
      $("signin-error").textContent = e.message === "signed out" ? "That token isn't right." : e.message;
    }
  }

  $("signin-form").addEventListener("submit", (e) => {
    e.preventDefault();
    token = $("token").value.trim();
    sessionStorage.setItem("tazuvi-token", token);
    $("token").value = "";
    signIn();
  });
  $("signout").addEventListener("click", signOut);

  $("enroll").addEventListener("submit", async (e) => {
    e.preventDefault();
    $("enroll-error").textContent = "";
    try {
      await api("/devices", { method: "POST", body: JSON.stringify({
        name: $("name").value, kind: $("kind").value, owner: $("owner").value, diskEncrypted: $("encrypted").checked,
      }) });
      $("enroll").reset();
      await refresh();
    } catch (err) { $("enroll-error").textContent = err.message; }
  });

  $("policy").addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      await api("/policy", { method: "PUT", body: JSON.stringify({
        requireDiskEncryption: $("p-encryption").checked, cameraAllowed: $("p-camera").checked,
        microphoneAllowed: $("p-mic").checked, onlyReviewedApps: $("p-apps").checked,
        lockAfterMinutes: Number($("p-lock").value),
      }) });
      $("policy-note").textContent = "Saved. Devices pick it up the next time they check in.";
      await refresh();
    } catch (err) { $("policy-note").textContent = err.message; }
  });

  if (token) signIn(); else signOut();
}

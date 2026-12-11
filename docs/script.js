// Rust Control Station — landing page
// Busca sempre a release mais nova (inclusive pré-lançamentos beta) e monta os botões de download.

const REPO = "Humerlok/rust-control-station";
const PT = document.documentElement.lang.startsWith("pt");
const L = PT ? {
  latest: "Versão mais nova", pre: " (pré-lançamento beta)", published: "publicada em",
  notes: "Notas da versão ↗", yours: "seu sistema", locale: "pt-BR",
  onlyHere: (u) => ` Os instaladores estão na <a href="${u}" target="_blank" rel="noopener">página da release</a>.`,
  fallback: (u) => `Os instaladores da versão mais nova ficam em <a href="${u}" target="_blank" rel="noopener">Releases no GitHub</a> — baixe o arquivo do seu sistema e da sua arquitetura.`,
  hero: (v) => `Baixar a versão ${v}`,
} : {
  latest: "Latest version", pre: " (beta pre-release)", published: "published on",
  notes: "Release notes ↗", yours: "your system", locale: "en-GB",
  onlyHere: (u) => ` The installers are on the <a href="${u}" target="_blank" rel="noopener">release page</a>.`,
  fallback: (u) => `Installers for the latest version live in <a href="${u}" target="_blank" rel="noopener">Releases on GitHub</a> — download the file for your system and architecture.`,
  hero: (v) => `Download version ${v}`,
};
const RELEASES_URL = `https://github.com/${REPO}/releases`;

// ---------- Abas das telas ----------
document.querySelectorAll(".tab").forEach((tab) => {
  tab.addEventListener("click", () => {
    document.querySelectorAll(".tab").forEach((t) => t.classList.toggle("active", t === tab));
    document.querySelectorAll(".screen").forEach((s) =>
      s.classList.toggle("active", s.id === `screen-${tab.dataset.screen}`));
  });
});

// ---------- Download dinâmico ----------
const infoEl = document.getElementById("release-info");
const groupsEl = document.getElementById("asset-groups");

function fmtSize(bytes) {
  if (!bytes) return "";
  const mb = bytes / 1048576;
  return mb >= 1 ? `${mb.toFixed(1).replace(".", ",")} MB` : `${Math.round(bytes / 1024)} KB`;
}
function fmtDate(iso) {
  return new Date(iso).toLocaleDateString(L.locale, { day: "numeric", month: "long", year: "numeric" });
}
function archOf(name) {
  const n = name.toLowerCase();
  if (/arm64|aarch64/.test(n)) return "ARM64";
  if (/x64|amd64|x86_64/.test(n)) return "x86_64";
  return "";
}
function kindOf(name) {
  const n = name.toLowerCase();
  if (n.endsWith(".exe") || n.endsWith(".msi")) return "Windows";
  if (/\.(deb|rpm|appimage)$/.test(n)) return "Linux";
  return null; // checksums e afins ficam só na página da release
}

const ua = navigator.userAgent.toLowerCase();
const myOS = ua.includes("win") ? "Windows" : ua.includes("linux") || ua.includes("android") ? "Linux" : null;
const myArch = /arm|aarch64/.test(ua) ? "ARM64" : "x86_64";

async function loadLatestRelease() {
  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}/releases?per_page=5`, {
      headers: { Accept: "application/vnd.github+json" },
    },{cache:'no-store'});
    if (!res.ok) throw new Error(`GitHub API ${res.status}`);
    const releases = await res.json();
    const rel = releases.find((r) => !r.draft);
    if (!rel) throw new Error("nenhuma release");

    const version = (rel.tag_name || "").replace(/^beta-?/i, "");
    const heroVersion = document.getElementById("hero-version");
    if (version && heroVersion) heroVersion.textContent = version + " ";
    if (infoEl) infoEl.innerHTML =
      `${L.latest}: <strong>${rel.name || rel.tag_name}</strong>` + (rel.prerelease ? L.pre : "") + `, ${L.published} ${fmtDate(rel.published_at)}. ` + `<a href="${rel.html_url}" target="_blank" rel="noopener">${L.notes}</a>`;

    const groups = { Windows: [], Linux: [] };
    for (const a of rel.assets || []) {
      const kind = kindOf(a.name);
      if (kind) groups[kind].push(a);
    }

    if (groupsEl) groupsEl.innerHTML = "";
    for (const [os, assets] of Object.entries(groups)) {
      if (!assets.length) continue;
      assets.sort((a, b) => a.name.localeCompare(b.name));
      const box = document.createElement("div");
      box.className = "asset-group";
      box.innerHTML = `<h3>${os === "Windows" ? "🪟" : "🐧"} ${os}</h3>`;
      for (const a of assets) {
        const arch = archOf(a.name);
        const recommended = os === myOS && arch === myArch;
        const link = document.createElement("a");
        link.className = "asset" + (recommended ? " recommended" : "");
        link.href = a.browser_download_url;
        link.innerHTML =
          `<span class="file">${a.name}</span>` +
          (recommended ? `<span class="tag">${L.yours}</span>` : "") +
          `<span class="meta">${arch ? arch + " · " : ""}${fmtSize(a.size)} ↓</span>`;
        box.appendChild(link);
      }
      if (groupsEl) groupsEl.appendChild(box);
    }

    if (groupsEl && infoEl && !groupsEl.children.length) {
      infoEl.innerHTML += L.onlyHere(rel.html_url);
    }
    const heroBtn = document.getElementById("hero-download");
    if (version && heroBtn) heroBtn.textContent = L.hero(version);
  } catch (err) {
    // Sem API (limite de taxa, offline): a página continua útil com o link direto.
    if (infoEl) infoEl.innerHTML = L.fallback(RELEASES_URL);
  }
}

if (infoEl || groupsEl || document.getElementById("hero-version")) loadLatestRelease();

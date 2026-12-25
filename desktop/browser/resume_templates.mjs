// ATS-ready HTML/CSS print templates rendered cleanly via Chromium page.pdf().
// Zero tables for layout, zero embedded images, real selectable vector text.

const esc = (v) =>
  String(v ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');

const cleanLink = (raw) => {
  const s = String(raw ?? '').trim();
  if (!s) return '';
  const href = /^https?:\/\//i.test(s) ? s : `https://${s}`;
  const label = s.replace(/^https?:\/\/(www\.)?/i, '').replace(/\/$/, '');
  return `<a href="${esc(href)}">${esc(label)}</a>`;
};

const listBullets = (items, max = 4) =>
  (Array.isArray(items) ? items : [])
    .map((b) => String(b ?? '').trim())
    .filter(Boolean)
    .slice(0, max)
    .map((b) => `<li>${esc(b)}</li>`)
    .join('');

const sectionSkills = (skills) => {
  if (!skills || typeof skills !== 'object') return '';
  return Object.entries(skills)
    .filter(([, vals]) => Array.isArray(vals) && vals.length)
    .map(
      ([cat, vals]) =>
        `<div class="skill-row"><strong>${esc(cat)}:</strong> ${esc(vals.join(', '))}</div>`
    )
    .join('');
};

const sectionExperience = (exp) =>
  (Array.isArray(exp) ? exp : [])
    .map(
      (e) => `
    <article class="entry">
      <div class="entry-head">
        <div><strong>${esc(e.role)}</strong>${e.company ? ` | ${esc(e.company)}` : ''}</div>
        <div class="meta">${esc(e.dates || '')}</div>
      </div>
      ${e.tech ? `<div class="tech">Tech: ${esc(Array.isArray(e.tech) ? e.tech.join(', ') : e.tech)}</div>` : ''}
      <ul>${listBullets(e.bullets, 4)}</ul>
    </article>`
    )
    .join('');

const sectionProjects = (projects, compact = false) =>
  (Array.isArray(projects) ? projects : [])
    .map(
      (p) => `
    <article class="entry">
      <div class="entry-head">
        <div><strong>${esc(p.name)}</strong>${p.badge ? ` <span class="badge">${esc(p.badge)}</span>` : ''}${p.repo_url ? ` · ${cleanLink(p.repo_url)}` : ''}</div>
        <div class="meta">${esc(p.dates || '')}</div>
      </div>
      ${p.tech ? `<div class="tech">${esc(Array.isArray(p.tech) ? p.tech.join(', ') : p.tech)}</div>` : ''}
      <ul>${listBullets(p.bullets, compact ? 2 : 3)}</ul>
    </article>`
    )
    .join('');

const sectionEducation = (edu) =>
  (Array.isArray(edu) ? edu : [])
    .map(
      (e) => `
    <article class="entry">
      <div class="entry-head">
        <div><strong>${esc(e.degree)}</strong>${e.institution ? ` — ${esc(e.institution)}` : ''}</div>
        <div class="meta">${esc(e.dates || '')}</div>
      </div>
      ${e.coursework ? `<div class="tech">Coursework: ${esc(e.coursework)}</div>` : ''}
    </article>`
    )
    .join('');

const sectionCerts = (certs) =>
  (Array.isArray(certs) ? certs : [])
    .filter(Boolean)
    .map((c) => `<li>${esc(c)}</li>`)
    .join('');

function baseCss(theme) {
  const isClassic = theme === 'classic_ats';
  const isModern = theme === 'modern_ai';
  const accent = isModern ? '#0f4c81' : '#111827';
  const font = isClassic
    ? `'Georgia', 'Times New Roman', serif`
    : `'Inter', 'Segoe UI', Arial, sans-serif`;
  const headingFont = isClassic
    ? `'Georgia', 'Times New Roman', serif`
    : `'Inter', 'Segoe UI', Arial, sans-serif`;

  return `
    @page { size: A4; margin: 0.38in 0.44in; }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      color: #111827;
      font-family: ${font};
      font-size: ${theme === 'fresher_impact' ? '8.9pt' : '9.2pt'};
      line-height: 1.28;
      background: #ffffff;
    }
    a { color: ${accent}; text-decoration: none; }
    header {
      text-align: ${isModern ? 'left' : 'center'};
      padding-bottom: 6px;
      margin-bottom: 7px;
      border-bottom: ${isModern ? `2px solid ${accent}` : '1.2px solid #111827'};
    }
    h1 {
      font-family: ${headingFont};
      margin: 0;
      font-size: 18pt;
      letter-spacing: ${isClassic ? '0.04em' : '-0.01em'};
      color: #0b1220;
    }
    .headline {
      font-size: 9.2pt;
      font-weight: 600;
      color: ${accent};
      margin-top: 2px;
      text-transform: uppercase;
      letter-spacing: 0.08em;
    }
    .contact {
      margin-top: 3px;
      font-size: 8.6pt;
      color: #374151;
    }
    .summary {
      margin: 0 0 6px;
      font-size: 8.9pt;
      color: #1f2937;
    }
    section { margin-top: 7px; break-inside: avoid; }
    h2 {
      font-family: ${headingFont};
      font-size: 9.6pt;
      text-transform: uppercase;
      letter-spacing: 0.07em;
      color: ${accent};
      margin: 0 0 4px;
      padding-bottom: 2px;
      border-bottom: 1px solid ${isModern ? '#cbd5e1' : '#374151'};
    }
    .entry { margin-bottom: 5px; break-inside: avoid; }
    .entry-head {
      display: flex;
      justify-content: space-between;
      align-items: baseline;
      gap: 10px;
      font-size: 9.1pt;
    }
    .meta { font-size: 8.5pt; color: #4b5563; white-space: nowrap; }
    .tech { font-size: 8.3pt; color: #374151; font-style: italic; margin: 1px 0 2px; }
    .badge {
      font-size: 7.8pt;
      font-weight: 600;
      color: ${accent};
      border: 1px solid ${isModern ? '#93c5fd' : '#d1d5db'};
      border-radius: 3px;
      padding: 0 4px;
      margin-left: 4px;
    }
    ul { margin: 1px 0 0 15px; padding: 0; }
    li { margin-bottom: 1.5px; }
    .skill-row { margin-bottom: 2px; font-size: 8.7pt; }
  `;
}

export function renderResumeHtml(profile, template = 'classic_ats', opts = {}) {
  const theme = ['classic_ats', 'modern_ai', 'fresher_impact'].includes(template)
    ? template
    : 'classic_ats';
  const compact = opts.onePage !== false;
  const contactParts = [
    profile.phone ? esc(profile.phone) : '',
    profile.email ? `<a href="mailto:${esc(profile.email)}">${esc(profile.email)}</a>` : '',
    profile.location ? esc(profile.location) : '',
    profile.linkedin ? cleanLink(profile.linkedin) : '',
    profile.github ? cleanLink(profile.github) : '',
  ].filter(Boolean);

  const blocks = {
    summary: profile.summary ? `<section><h2>Summary</h2><p class="summary">${esc(profile.summary)}</p></section>` : '',
    skills: sectionSkills(profile.skills) ? `<section><h2>Technical Skills</h2>${sectionSkills(profile.skills)}</section>` : '',
    experience: sectionExperience(profile.experience) ? `<section><h2>Experience</h2>${sectionExperience(profile.experience)}</section>` : '',
    projects: sectionProjects(profile.projects, compact) ? `<section><h2>Projects</h2>${sectionProjects(profile.projects, compact)}</section>` : '',
    education: sectionEducation(profile.education) ? `<section><h2>Education</h2>${sectionEducation(profile.education)}</section>` : '',
    certs: sectionCerts(profile.certifications) ? `<section><h2>Achievements & Certifications</h2><ul>${sectionCerts(profile.certifications)}</ul></section>` : '',
  };

  const order =
    theme === 'fresher_impact'
      ? ['summary', 'education', 'projects', 'experience', 'skills', 'certs']
      : theme === 'modern_ai'
        ? ['summary', 'skills', 'experience', 'projects', 'education', 'certs']
        : ['summary', 'skills', 'experience', 'projects', 'education', 'certs'];

  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <title>${esc(profile.name || 'Resume')}</title>
  <style>${baseCss(theme)}</style>
</head>
<body>
  <header>
    <h1>${esc(profile.name || 'Candidate Name')}</h1>
    ${profile.headline ? `<div class="headline">${esc(profile.headline)}</div>` : ''}
    <div class="contact">${contactParts.join(' &nbsp;|&nbsp; ')}</div>
  </header>
  ${order.map((k) => blocks[k]).join('\n')}
</body>
</html>`;
}

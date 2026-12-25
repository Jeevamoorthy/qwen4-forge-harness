#!/usr/bin/env node
// Real ATS PDF CLI: write, edit (JSON -> ATS template -> Chromium page.pdf()), and read (via qwen4-pane pdf-read).
import { chromium } from 'playwright-core';
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { renderResumeHtml } from './resume_templates.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));
const rootDir = resolve(__dirname, '..', '..');

function parseArgs(argv) {
  const out = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const key = a.slice(2);
      const next = argv[i + 1];
      if (!next || next.startsWith('--')) out[key] = true;
      else { out[key] = next; i++; }
    } else {
      out._.push(a);
    }
  }
  return out;
}

function findBrowserExe() {
  const bases = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles, process.env.LOCALAPPDATA].filter(Boolean);
  const exe = bases.flatMap(b => [
    join(b, 'Microsoft', 'Edge', 'Application', 'msedge.exe'),
    join(b, 'Google', 'Chrome', 'Application', 'chrome.exe'),
  ]).find(existsSync);
  if (!exe) throw new Error('Install Microsoft Edge or Google Chrome to render PDFs.');
  return exe;
}

function findRustBin() {
  const candidates = [
    join(rootDir, 'target', 'release', 'qwen4-pane.exe'),
    join(rootDir, 'target', 'debug', 'qwen4-pane.exe'),
  ];
  return candidates.find(existsSync) || null;
}

async function renderPdfFromHtml(html, outPath) {
  const absOut = resolve(outPath);
  mkdirSync(dirname(absOut), { recursive: true });
  const browser = await chromium.launch({
    executablePath: findBrowserExe(),
    headless: true,
    args: ['--no-first-run', '--no-default-browser-check', '--disable-gpu'],
  });
  try {
    const page = await browser.newPage();
    await page.setContent(html, { waitUntil: 'load', timeout: 15000 });
    await page.pdf({
      path: absOut,
      format: 'A4',
      printBackground: true,
      preferCSSPageSize: true,
    });
    const heightPx = await page.evaluate(() => document.documentElement.scrollHeight);
    const bytes = statSync(absOut).size;
    return { ok: true, out: absOut, bytes, pages_estimate: Math.max(1, Math.ceil(heightPx / 1080)) };
  } finally {
    await browser.close();
  }
}

function readPdfText(pdfPath) {
  const absIn = resolve(pdfPath);
  if (!existsSync(absIn)) throw new Error(`PDF not found: ${absIn}`);
  const bin = findRustBin();
  if (!bin) throw new Error('qwen4-pane.exe not found. Run: cargo build --release --offline');
  return execFileSync(bin, ['pdf-read', absIn], { encoding: 'utf8', maxBuffer: 10 * 1024 * 1024 });
}

const args = parseArgs(process.argv.slice(2));
const cmd = args._[0];

try {
  if (cmd === 'read') {
    const text = readPdfText(args.in || args._[1]);
    process.stdout.write(text);
  } else if (cmd === 'write' || cmd === 'edit') {
    const profilePath = resolve(args.profile || join(rootDir, 'Qwen4_Workspace', 'resume', 'master_profile.json'));
    if (!existsSync(profilePath)) throw new Error(`Profile JSON not found: ${profilePath}`);
    let profile = JSON.parse(readFileSync(profilePath, 'utf8'));
    if (cmd === 'edit' && args.patch) {
      const patch = JSON.parse(readFileSync(resolve(args.patch), 'utf8'));
      profile = { ...profile, ...patch };
      if (args.save) writeFileSync(profilePath, JSON.stringify(profile, null, 2));
    }
    const template = args.template || 'classic_ats';
    const outPath = args.out || join(rootDir, 'Qwen4_Workspace', 'resume', 'exports', `resume_${template}.pdf`);
    const html = args.html ? readFileSync(resolve(args.html), 'utf8') : renderResumeHtml(profile, template, { onePage: args['two-page'] !== true });
    const res = await renderPdfFromHtml(html, outPath);
    process.stdout.write(JSON.stringify(res, null, 2) + '\n');
  } else {
    process.stderr.write('Usage:\n  node pdf_cli.mjs read --in <file.pdf>\n  node pdf_cli.mjs write --profile <profile.json> [--template classic_ats|modern_ai|fresher_impact] --out <file.pdf>\n  node pdf_cli.mjs edit --profile <profile.json> --patch <patch.json> [--save] [--template ...] --out <file.pdf>\n');
    process.exit(1);
  }
} catch (err) {
  process.stderr.write(String(err.message || err) + '\n');
  process.exit(1);
}

#!/usr/bin/env node
// Strict ATS-Ready Automated Pipeline: JD -> GitHub Repo Matcher -> Clean Curated Bullets -> 1-Page Vector PDF.
// Zero raw HTML, zero emojis, zero badge URLs, zero README junk, ASCII-safe hyphens.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const rootDir = resolve(__dirname, '..', '..');
const MASTER_PATH = join(rootDir, 'Qwen4_Workspace', 'resume', 'master_profile.json');
const REPOS_PATH = join(rootDir, 'Qwen4_Workspace', 'resume', 'github_projects.json');
const EXPORT_DIR = join(rootDir, 'Qwen4_Workspace', 'resume', 'exports');
const PATCH_DIR = join(rootDir, 'Qwen4_Workspace', 'resume', 'patches');
const PDF_CLI = join(__dirname, 'pdf_cli.mjs');

// Verified, ATS-grade, human-written project entries mapped to real GitHub repos (zero emojis, zero fluff, zero fake metrics).
const CURATED_PROJECTS = {
  'qwen4-local-agent': {
    title: 'Qwen4 Forge - Local AI Agent Workspace',
    tech: ['Rust', 'llama.cpp', 'CUDA 12.4', 'MCP', 'SQLite'],
    bullets: [
      'Built a single-binary local AI agent workspace supporting 64K context at 59.58-61.47 tok/s on 8 GB VRAM.',
      'Implemented SQLite execution control, context compaction, and MCP tool integration for autonomous local workflows.',
    ],
  },
  'bulk-certificate-api': {
    title: 'Bulk Certificate Generator API',
    tech: ['Python 3.10+', 'FastAPI', 'SQLAlchemy 2.0', 'SQLite', 'ReportLab', 'pytest'],
    bullets: [
      'Built a FastAPI backend accepting batch recipient payloads to generate individual PDF certificates from templates.',
      'Implemented SQLAlchemy progress tracking, individual and ZIP retrieval endpoints, and automated pytest test coverage.',
    ],
  },
  'AUTO_RFP': {
    title: 'Proposera AI - Autonomous RFP Engine',
    tech: ['Python', 'LLMs', 'RAG', 'Streamlit'],
    bullets: [
      'Built a multi-agent RAG pipeline ingesting RFP documents to draft structured, source-grounded proposals.',
      'Delivered an interactive Streamlit dashboard enabling non-technical teams to review and edit generated drafts.',
    ],
  },
  'VisionCraft': {
    title: 'VisionCraft (SEWAI) - Edge Workflow AI',
    tech: ['Python', 'YOLOv8-Pose', 'OpenCV', 'Multimodal AI'],
    bullets: [
      'Developed real-time worker pose estimation and machine-centric piece-work counting for production line monitoring.',
      'Paired edge vision pipelines with local multimodal AI auditing to flag workflow delays and anomalies.',
    ],
  },
  'graphaudit': {
    title: 'GraphAudit - Explainable AI Fraud Review',
    tech: ['PyTorch', 'GNN', 'JavaScript', 'React'],
    bullets: [
      'Built an interactive fraud-review web application studying explanation quality and human over-reliance in AI decisions.',
      'Displayed triggering relationships alongside anomaly scores to support faster, interpretable analyst review.',
    ],
  },
  'certificate-wallet-App': {
    title: 'Certificate Wallet - Offline-First Mobile App',
    tech: ['Dart', 'Flutter', 'SQLite'],
    bullets: [
      'Built an offline-first mobile application to digitize, store, and verify certificates locally with SQLite persistence.',
      'Designed fast local search and structured record storage for reliable access without network connectivity.',
    ],
  },
  'trellis-3d-studio': {
    title: 'TRELLIS 3D Studio - Local Neural 3D Suite',
    tech: ['Python', 'CUDA', '3D Reconstruction', 'HTML'],
    bullets: [
      'Built a local GPU-accelerated 3D generation and modular rigging workflow targeting NVIDIA RTX hardware.',
      'Connected 2D concept inputs to structured 3D mesh outputs for downstream rendering and animation pipelines.',
    ],
  },
  'memory_optimizer': {
    title: 'Memory Optimizer',
    tech: ['C++', 'Systems Programming'],
    bullets: [
      'Implemented a C++ memory-optimization utility focused on reducing allocation overhead and improving runtime efficiency.',
    ],
  },
  'TRAFFIC-ANALYSIS': {
    title: 'Traffic Analysis System',
    tech: ['Python', 'OpenCV', 'Computer Vision'],
    bullets: [
      'Built a computer-vision traffic monitoring pipeline detecting and counting vehicles from live video feeds.',
    ],
  },
  'live-sign-translator': {
    title: 'Live Sign Language Translator',
    tech: ['Python', 'Computer Vision', 'Deep Learning'],
    bullets: [
      'Built a real-time sign-language recognition prototype translating camera gestures into readable text output.',
    ],
  },
  'Autonomous-Industrial-Path-Navigator-State-Aware-': {
    title: 'Autonomous Industrial Path Navigator',
    tech: ['Python', 'Path Planning', 'State Estimation'],
    bullets: [
      'Developed a state-aware navigation system computing collision-free paths for industrial automation scenarios.',
    ],
  },
  'ai-resume-reviewer': {
    title: 'ResumeAI - Job Description Matcher',
    tech: ['TypeScript', 'Next.js', 'Supabase', 'OpenAI API'],
    bullets: [
      'Built a full-stack web application parsing PDF, DOCX, and TXT resumes to evaluate relevance against job descriptions.',
    ],
  },
  'Fraud_detection': {
    title: 'Fraud Detection Engine',
    tech: ['JavaScript', 'Graph Analysis', 'ML'],
    bullets: [
      'Implemented transaction anomaly detection workflows identifying suspicious multi-account patterns.',
    ],
  },
};

const TECH_TERMS = [
  'python', 'rust', 'c++', 'java', 'javascript', 'typescript', 'sql', 'sqlite', 'mysql', 'postgresql', 'mongodb',
  'fastapi', 'flask', 'django', 'node', 'react', 'nextjs', 'streamlit', 'docker', 'kubernetes', 'aws', 'gcp', 'azure',
  'pytorch', 'tensorflow', 'sklearn', 'scikit-learn', 'xgboost', 'keras', 'transformers', 'huggingface', 'langchain',
  'llm', 'llms', 'rag', 'agent', 'agents', 'agentic', 'mcp', 'nlp', 'cv', 'computer vision', 'opencv', 'yolo', 'yolov8',
  'deepstream', 'cuda', 'gpu', 'inference', 'pose', 'ocr', 'gnn', 'graph', 'fraud', 'detection', 'classification',
  'rest', 'api', 'apis', 'backend', 'microservices', 'redis', 'kafka', 'linux', 'git', 'ci/cd', 'pytest', 'dart', 'flutter',
  'three.js', 'webgl', '3d', 'multimodal', 'whisper', 'stt', 'tts', 'embedding', 'vector', 'faiss', 'chroma', 'qdrant',
  'mlops', 'onnx', 'tensorrt', 'vllm', 'llama.cpp', 'machine learning', 'deep learning', 'data science', 'analytics',
];

const JUNK_BULLET_RE = /<[^>]+>|align=|shields\.io|\.svg|\.png|badge|setup\s+run|interactive\s+docs|license|installation|!\s*$/i;
const EMOJI_RE = /[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}\u{FE0F}]/gu;

function cleanAscii(s) {
  return String(s || '')
    .replace(EMOJI_RE, '')
    .replace(/<[^>]+>/g, ' ')
    .replace(/!\[[^\]]*\]\([^)]*\)/g, ' ')
    .replace(/https?:\/\/\S+/g, ' ')
    .replace(/[—–]/g, '-')
    .replace(/[•·]/g, ' ')
    .replace(/[’‘]/g, "'")
    .replace(/[“”]/g, '"')
    .replace(/\s+/g, ' ')
    .trim();
}

function titleCaseRepo(name) {
  return String(name || '')
    .replace(/[-_]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .split(' ')
    .map(w => (/^(api|ai|ml|rfp|llm|rag|gnn|3d|sdk|sql|cuda|ocr|cv|nlp)$/i.test(w) ? w.toUpperCase() : w.charAt(0).toUpperCase() + w.slice(1)))
    .join(' ');
}

function strictBulletsForRepo(repo) {
  const curated = CURATED_PROJECTS[repo.name];
  if (curated) return curated;

  const raw = cleanAscii(repo.description || repo.readme_summary || '');
  const sents = raw
    .split(/(?<=[.!?])\s+|\s+---\s+/)
    .map(s => s.replace(/^[*\-\s]+/, '').trim())
    .filter(s => s.length >= 35 && s.length <= 145)
    .filter(s => !JUNK_BULLET_RE.test(s))
    .filter(s => s.split(/\s+/).length >= 6);

  const fallback = `Built ${titleCaseRepo(repo.name)} using ${repo.language || 'modern software stack'} with full source code published on GitHub.`;
  return {
    title: titleCaseRepo(repo.name),
    tech: [repo.language, ...(Array.isArray(repo.topics) ? repo.topics.slice(0, 3) : [])].filter(Boolean),
    bullets: sents.length ? sents.slice(0, 2) : [fallback],
  };
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    if (argv[i].startsWith('--')) {
      const k = argv[i].slice(2);
      const v = argv[i + 1];
      if (!v || v.startsWith('--')) out[k] = true;
      else { out[k] = v; i++; }
    }
  }
  return out;
}

function slugify(s) {
  return String(s || 'resume').toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 48) || 'resume';
}

function extractKeywords(text) {
  const lower = String(text || '').toLowerCase();
  const found = new Set();
  for (const term of TECH_TERMS) {
    if (lower.includes(term)) found.add(term);
  }
  return [...found];
}

function scoreRepo(repo, jdKeywords, jdLower) {
  const curated = CURATED_PROJECTS[repo.name];
  const hay = [
    repo.name || '',
    repo.description || '',
    repo.language || '',
    ...(Array.isArray(repo.topics) ? repo.topics : []),
    ...(curated ? [curated.title, ...curated.tech, ...curated.bullets] : [repo.readme_summary || '']),
  ].join(' ').toLowerCase();

  let score = 0;
  const matched = [];
  for (const kw of jdKeywords) {
    if (hay.includes(kw)) {
      score += kw.length >= 5 ? 6 : 4;
      matched.push(kw);
    }
  }
  score += Math.min(4, (repo.stars || 0) * 2);
  if (curated) score += 3;
  if (/portfolio/.test((repo.name || '').toLowerCase()) && !jdLower.includes('frontend')) score -= 8;
  if (/paper-voyage/.test((repo.name || '').toLowerCase()) && !/game|three|webgl|3d/.test(jdLower)) score -= 8;
  if (/certificate-wallet/.test((repo.name || '').toLowerCase()) && !/flutter|dart|mobile/.test(jdLower)) score -= 5;
  return { score, matched };
}

function buildRoleSummary(role, track) {
  if (track === 'backend') {
    return 'Final-year B.Tech AI & Data Science developer focused on backend APIs, data pipelines, and real-time systems. Built a FastAPI batch PDF generation service with SQLAlchemy/SQLite and automated pytest coverage, a single-binary Rust local agent runtime with SQLite execution tracking, and production Python services. National Finalist at the NIDAR Innovation Challenge.';
  }
  if (track === 'cv') {
    return 'Final-year B.Tech AI & Data Science developer building low-latency computer vision and GPU-accelerated inference pipelines. Architected a 5-stream NVIDIA DeepStream CCTV analytics system on CUDA, YOLOv8-Pose edge workflow auditing, and a NIDAR National Finalist aerial human-detection system in YOLO and OpenCV.';
  }
  if (track === 'genai') {
    return 'Final-year B.Tech AI & Data Science developer building local LLM agent systems, MCP tool runtimes, and source-grounded RAG pipelines. Shipped a 64K-context Rust local AI agent running at 59.58-61.47 tok/s on 8 GB VRAM, a multi-agent RFP generation engine (Python, LLMs, RAG, Streamlit), and real-time vision pipelines.';
  }
  return `Final-year B.Tech AI & Data Science developer shipping ${role.toLowerCase()} systems end to end across backend APIs, computer vision, and LLM applications. Built a 5-stream NVIDIA DeepStream CCTV pipeline, a local 64K-context AI agent, and a multi-agent RAG engine. National Finalist at the NIDAR Innovation Challenge.`;
}

function tailorSkills(masterSkills, repos, jdKeywords, track) {
  // Only include skills verified in master_profile.json or actual synced GitHub repos (never invent skills).
  const verified = structuredClone(masterSkills || {});
  const repoHay = repos.map(r => [r.language || '', ...(r.topics || [])].join(' ')).join(' ').toLowerCase();
  const pushIfVerified = (cat, skill, token) => {
    if (!verified[cat]) verified[cat] = [];
    if (!verified[cat].includes(skill) && repoHay.includes(token)) verified[cat].push(skill);
  };
  pushIfVerified('Languages', 'Rust', 'rust');
  pushIfVerified('Languages', 'TypeScript', 'typescript');
  pushIfVerified('Languages', 'JavaScript', 'javascript');
  pushIfVerified('Languages', 'Dart', 'dart');

  // Reorder skills inside each category so JD-matching items appear first (highest ATS visibility).
  const orderedCats = {};
  for (const [cat, items] of Object.entries(verified)) {
    const arr = Array.isArray(items) ? [...items] : [];
    arr.sort((a, b) => {
      const am = jdKeywords.some(k => a.toLowerCase().includes(k)) ? 1 : 0;
      const bm = jdKeywords.some(k => b.toLowerCase().includes(k)) ? 1 : 0;
      return bm - am;
    });
    orderedCats[cat] = arr;
  }

  // Reorder skill categories based on target role track.
  const priority = track === 'backend'
    ? ['Languages', 'Backend & APIs', 'Databases', 'Tools & Fundamentals', 'Deep Learning & AI', 'Real-Time & GPU', 'Computer Vision']
    : track === 'cv'
      ? ['Computer Vision', 'Real-Time & GPU', 'Deep Learning & AI', 'Languages', 'Backend & APIs', 'Databases', 'Tools & Fundamentals']
      : track === 'genai'
        ? ['Deep Learning & AI', 'Languages', 'Backend & APIs', 'Real-Time & GPU', 'Databases', 'Computer Vision', 'Tools & Fundamentals']
        : Object.keys(orderedCats);

  const out = {};
  for (const k of priority) {
    if (orderedCats[k]) out[k] = orderedCats[k];
  }
  for (const [k, v] of Object.entries(orderedCats)) {
    if (!out[k]) out[k] = v;
  }
  return out;
}

export function buildTailoredResume({ company = 'Company', role = 'Software Developer', jdText = '', template = '', maxProjects = 4 }) {
  if (!existsSync(MASTER_PATH)) throw new Error(`Missing master profile: ${MASTER_PATH}`);
  const master = JSON.parse(readFileSync(MASTER_PATH, 'utf8'));
  const repos = existsSync(REPOS_PATH) ? JSON.parse(readFileSync(REPOS_PATH, 'utf8')) : [];
  const jdLower = String(jdText || role).toLowerCase();
  const jdKeywords = extractKeywords(`${role} ${jdText}`);

  const track = /computer vision|opencv|yolo|deepstream|video|cuda|pose/.test(jdLower)
    ? 'cv'
    : /rag|llm|agent|agentic|genai|mcp|prompt|transformers/.test(jdLower)
      ? 'genai'
      : /backend|fastapi|flask|rest|api|sql|database|server/.test(jdLower)
        ? 'backend'
        : 'general';

  const chosenTemplate = template || (
    track === 'cv' || track === 'genai' ? 'modern_ai'
      : /intern|fresher|graduate|junior|trainee/.test(jdLower) ? 'fresher_impact'
        : 'classic_ats'
  );

  const ranked = repos
    .map(repo => ({ repo, ...scoreRepo(repo, jdKeywords, jdLower) }))
    .filter(x => x.score > 0)
    .sort((a, b) => b.score - a.score)
    .slice(0, maxProjects);

  const selectedProjects = ranked.length
    ? ranked.map(({ repo }) => {
        const clean = strictBulletsForRepo(repo);
        return {
          name: clean.title,
          repo_url: repo.url,
          tech: clean.tech,
          bullets: clean.bullets.map(cleanAscii).filter(Boolean),
        };
      })
    : (master.projects || []).slice(0, maxProjects);

  const patch = {
    headline: cleanAscii(role),
    summary: buildRoleSummary(cleanAscii(role), track),
    skills: tailorSkills(master.skills, repos, jdKeywords, track),
    projects: selectedProjects,
  };

  mkdirSync(PATCH_DIR, { recursive: true });
  mkdirSync(EXPORT_DIR, { recursive: true });
  const slug = `${slugify(company)}_${slugify(role)}`;
  const patchPath = join(PATCH_DIR, `${slug}.json`);
  const outPdf = join(EXPORT_DIR, `${slug}.pdf`);
  writeFileSync(patchPath, JSON.stringify(patch, null, 2));

  const cliOut = execFileSync(process.execPath, [
    PDF_CLI, 'edit', '--profile', MASTER_PATH, '--patch', patchPath, '--template', chosenTemplate, '--out', outPdf,
  ], { encoding: 'utf8' });
  const pdfMeta = JSON.parse(cliOut);

  const profileHay = JSON.stringify({ ...master, ...patch }).toLowerCase();
  const matchedTerms = jdKeywords.filter(k => profileHay.includes(k));
  const missingTerms = jdKeywords.filter(k => !profileHay.includes(k));
  const keywordPct = jdKeywords.length ? Math.round((matchedTerms.length / jdKeywords.length) * 100) : 100;

  return {
    ok: true,
    company,
    role,
    template: chosenTemplate,
    pdf_path: pdfMeta.out,
    bytes: pdfMeta.bytes,
    pages_estimate: pdfMeta.pages_estimate,
    patch_path: patchPath,
    ats_keyword_match_pct: keywordPct,
    matched_keywords: matchedTerms.slice(0, 15),
    missing_keywords: missingTerms.slice(0, 15),
    matched_projects: ranked.map(r => ({
      name: r.repo.name,
      url: r.repo.url,
      score: r.score,
      matched: r.matched.slice(0, 6),
    })),
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = parseArgs(process.argv.slice(2));
  const jdText = args['jd-file'] ? readFileSync(resolve(args['jd-file']), 'utf8') : (args.jd || '');
  const res = buildTailoredResume({
    company: args.company || 'Company',
    role: args.role || 'Software Developer',
    jdText,
    template: args.template || '',
    maxProjects: Number(args.max || 4),
  });
  process.stdout.write(JSON.stringify(res, null, 2) + '\n');
}

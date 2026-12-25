export type PermissionMode = 'ask' | 'auto_edit' | 'full_auto';
export type ThemeMode = 'dark' | 'light' | 'system';

export interface SessionSummary {
  id: string;
  created_at: number;
  title: string;
}

export interface FileEntry {
  name: string;
  path: string;
  is_dir: boolean;
  depth: number;
  git: string;
}

export interface StepItem {
  turn_id: string;
  index: number;
  kind: 'thinking' | 'tool';
  title: string;
  raw: string;
  done: boolean;
  toolName?: string;
  args?: Record<string, unknown>;
}

export interface FileDiffItem {
  turn_id: string;
  path: string;
  diff: string;
  added: number;
  removed: number;
}

export interface ArtifactItem {
  id: string;
  turn_id: string;
  title: string;
  kind: string;
  path?: string | null;
  content?: string;
}

export interface ApprovalRequest {
  approval_id: string;
  turn_id: string;
  tool_name: string;
  args: Record<string, unknown>;
  reason: string;
}

export interface ChatMessage {
  id: string;
  role: 'user' | 'assistant' | 'tool';
  content: string;
  images?: string[];
  turn_id?: string;
  steps?: StepItem[];
  diffs?: FileDiffItem[];
  artifacts?: ArtifactItem[];
  tok_per_s?: number;
  runStatus?: string;
}

export interface Telemetry {
  engine_online: boolean;
  upstream: string;
  vram: { used_mib: number; total_mib: number; free_mib: number } | null;
  ctx_size?: number | null;
  ctx_used?: number | null;
  last_tok_per_s: number | null;
  active_model?: string;
  selected_model?: string;
  live_model?: string | null;
  model_mismatch?: boolean;
  workspace: string;
}

export interface ModelInfo {
  file: string;
  name: string;
  size_gb: number;
  mmproj: string | null;
  kind: string;
  active: boolean;
}

export interface McpServerInfo {
  name: string;
  command: string;
  args: string[];
}

export interface RightTab {
  id: string;
  kind: 'code' | 'diff' | 'artifact' | 'web' | 'resume' | 'jobs';
  title: string;
  path?: string;
  content: string;
  draft?: string;
  artifactId?: string;
  artifactKind?: string;
  turnId?: string;
}

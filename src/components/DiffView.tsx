import { useMemo } from "react";
import hljs from "highlight.js/lib/common";
import { cn } from "../lib/utils";

type DiffRow =
  | { kind: "hunk"; text: string }
  | { kind: "meta"; text: string }
  | {
      kind: "add" | "del" | "ctx";
      num: number | null;
      html: string;
    };

type ParsedRow = {
  kind: "hunk" | "meta" | "add" | "del" | "ctx";
  text: string;
  oldNo: number | null;
  newNo: number | null;
};

const LANGUAGE_BY_EXT: Record<string, string> = {
  ts: "typescript",
  mts: "typescript",
  cts: "typescript",
  tsx: "javascript",
  jsx: "javascript",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  json: "json",
  jsonc: "json",
  css: "css",
  scss: "scss",
  less: "less",
  html: "xml",
  htm: "xml",
  xml: "xml",
  svg: "xml",
  vue: "xml",
  md: "markdown",
  mdx: "markdown",
  markdown: "markdown",
  py: "python",
  rs: "rust",
  go: "go",
  java: "java",
  kt: "kotlin",
  kts: "kotlin",
  c: "c",
  h: "c",
  cpp: "cpp",
  cc: "cpp",
  cxx: "cpp",
  hpp: "cpp",
  cs: "csharp",
  rb: "ruby",
  php: "php",
  swift: "swift",
  sh: "bash",
  bash: "bash",
  zsh: "bash",
  ps1: "powershell",
  sql: "sql",
  yml: "yaml",
  yaml: "yaml",
  toml: "ini",
  ini: "ini",
  diff: "diff",
  patch: "diff",
  lua: "lua",
  r: "r",
  dart: "dart",
  scala: "scala",
  pl: "perl",
  perl: "perl",
};

const MAX_HIGHLIGHT_CHARS = 80_000;
const MAX_HIGHLIGHT_LINES = 2500;

function escapeHtml(value: string) {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

function cleanDiffPath(raw: string) {
  let value = raw.split("\t")[0].trim();
  if (
    value.length >= 2 &&
    value.startsWith('"') &&
    value.endsWith('"')
  ) {
    value = value.slice(1, -1);
  }
  if (value === "/dev/null") return undefined;
  value = value.replace(/^[ab]\//, "");
  return value || undefined;
}

function languageFor(path?: string) {
  if (!path) return null;
  const name = (path.split(/[\\/]/).pop() ?? "").toLowerCase();
  if (name === "dockerfile") return "dockerfile";
  if (name === "makefile") return "makefile";
  const ext = name.includes(".") ? name.split(".").pop()! : "";
  const language = LANGUAGE_BY_EXT[ext];
  return language && hljs.getLanguage(language) ? language : null;
}

function splitHighlightedLines(html: string): string[] {
  const lines: string[] = [];
  const stack: string[] = [];
  let current = "";
  let index = 0;
  while (index < html.length) {
    const char = html[index];
    if (char === "<") {
      const end = html.indexOf(">", index);
      if (end === -1) {
        current += html.slice(index);
        break;
      }
      const tag = html.slice(index, end + 1);
      if (tag.startsWith("</")) stack.pop();
      else if (!tag.endsWith("/>")) stack.push(tag);
      current += tag;
      index = end + 1;
    } else if (char === "\n") {
      if (stack.length > 0) current += "</span>".repeat(stack.length);
      lines.push(current);
      current = stack.join("");
      index += 1;
    } else {
      current += char;
      index += 1;
    }
  }
  lines.push(current);
  return lines;
}

function highlightLines(code: string, language: string | null): string[] {
  const plain = code.split("\n").map(escapeHtml);
  if (
    !language ||
    code.length > MAX_HIGHLIGHT_CHARS ||
    plain.length > MAX_HIGHLIGHT_LINES
  ) {
    return plain;
  }
  try {
    const html = hljs.highlight(code, {
      language,
      ignoreIllegals: true,
    }).value;
    const lines = splitHighlightedLines(html);
    return lines.length === plain.length ? lines : plain;
  } catch {
    return plain;
  }
}

function highlightLine(line: string, language: string | null) {
  return highlightLines(line, language)[0] ?? escapeHtml(line);
}

function buildHunkRows(
  lines: string[],
  language: string | null,
): { rows: DiffRow[]; isNew: boolean } {
  const groups: ParsedRow[][] = [];
  let current: ParsedRow[] = [];
  let inHunk = false;
  let oldLine = 0;
  let newLine = 0;
  let sawDeletion = false;
  let sawContext = false;

  const push = () => {
    if (current.length > 0) {
      groups.push(current);
      current = [];
    }
  };
  const startHunk = (line: string, match: RegExpExecArray) => {
    push();
    oldLine = Number(match[1]);
    newLine = Number(match[2]);
    inHunk = true;
    current.push({
      kind: "hunk",
      text: line,
      oldNo: oldLine,
      newNo: newLine,
    });
  };

  for (const line of lines) {
    if (line.startsWith("@@")) {
      const match = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
      if (match) {
        startHunk(line, match);
        continue;
      }
    }
    if (!inHunk) continue;
    if (line.startsWith("\\")) {
      current.push({ kind: "meta", text: line.trim(), oldNo: null, newNo: null });
      continue;
    }
    if (line === "") {
      sawContext = true;
      current.push({
        kind: "ctx",
        text: "",
        oldNo: oldLine,
        newNo: newLine,
      });
      oldLine += 1;
      newLine += 1;
      continue;
    }
    const tag = line[0];
    const text = line.slice(1);
    if (tag === "+") {
      current.push({ kind: "add", text, oldNo: null, newNo: newLine });
      newLine += 1;
    } else if (tag === "-") {
      sawDeletion = true;
      current.push({ kind: "del", text, oldNo: oldLine, newNo: null });
      oldLine += 1;
    } else if (tag === " ") {
      sawContext = true;
      current.push({
        kind: "ctx",
        text,
        oldNo: oldLine,
        newNo: newLine,
      });
      oldLine += 1;
      newLine += 1;
    } else {
      current.push({ kind: "meta", text: line, oldNo: null, newNo: null });
    }
  }
  push();

  const oldCode: string[] = [];
  const newCode: string[] = [];
  for (const group of groups) {
    for (const row of group) {
      if (row.kind === "ctx") {
        oldCode.push(row.text);
        newCode.push(row.text);
      } else if (row.kind === "del") {
        oldCode.push(row.text);
      } else if (row.kind === "add") {
        newCode.push(row.text);
      }
    }
  }
  const oldHighlighted = highlightLines(oldCode.join("\n"), language);
  const newHighlighted = highlightLines(newCode.join("\n"), language);
  let oldIndex = 0;
  let newIndex = 0;
  const rows: DiffRow[] = [];

  groups.forEach((group, groupIndex) => {
    const header = group[0]?.kind === "hunk" ? group[0] : null;
    const hasContent = group.some((row) => row.kind !== "hunk");
    if (!hasContent) return;
    if (header) {
      const startsAtTop =
        groupIndex === 0 &&
        (header.oldNo ?? 1) <= 1 &&
        (header.newNo ?? 1) <= 1;
      if (!startsAtTop) {
        rows.push({ kind: "hunk", text: header.text });
      }
    }
    for (const row of group) {
      if (row.kind === "hunk") continue;
      if (row.kind === "meta") {
        rows.push({ kind: "meta", text: row.text });
        continue;
      }
      if (row.kind === "ctx") {
        rows.push({
          kind: "ctx",
          num: row.newNo,
          html: newHighlighted[newIndex] ?? escapeHtml(row.text),
        });
        oldIndex += 1;
        newIndex += 1;
      } else if (row.kind === "add") {
        rows.push({
          kind: "add",
          num: row.newNo,
          html: newHighlighted[newIndex] ?? escapeHtml(row.text),
        });
        newIndex += 1;
      } else {
        rows.push({
          kind: "del",
          num: row.oldNo,
          html: oldHighlighted[oldIndex] ?? escapeHtml(row.text),
        });
        oldIndex += 1;
      }
    }
  });

  return {
    rows,
    isNew: groups.length > 0 && !sawDeletion && !sawContext,
  };
}

function buildPlainRows(
  lines: string[],
  language: string | null,
): { rows: DiffRow[]; isNew: boolean } {
  const rows: DiffRow[] = [];
  let oldLine = 1;
  let newLine = 1;
  let sawDeletion = false;
  let sawContext = false;
  for (const line of lines) {
    if (line.startsWith("--- ") || line.startsWith("+++ ")) continue;
    if (line.startsWith("+")) {
      rows.push({
        kind: "add",
        num: newLine,
        html: highlightLine(line.slice(1), language),
      });
      newLine += 1;
    } else if (line.startsWith("-")) {
      sawDeletion = true;
      rows.push({
        kind: "del",
        num: oldLine,
        html: highlightLine(line.slice(1), language),
      });
      oldLine += 1;
    } else {
      const text = line.startsWith(" ") ? line.slice(1) : line;
      if (text.length === 0 && line.length === 0) continue;
      sawContext = true;
      rows.push({
        kind: "ctx",
        num: newLine,
        html: highlightLine(text, language),
      });
      oldLine += 1;
      newLine += 1;
    }
  }
  return { rows, isNew: rows.length > 0 && !sawDeletion && !sawContext };
}

function buildDiff(diff: string, path?: string) {
  const lines = diff.replace(/\r\n/g, "\n").split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") lines.pop();
  let languagePath = path;
  if (!languagePath) {
    for (const line of lines) {
      if (line.startsWith("+++ ")) {
        languagePath = cleanDiffPath(line.slice(4));
        break;
      }
      if (line.startsWith("--- ")) {
        languagePath = cleanDiffPath(line.slice(4));
        break;
      }
    }
  }
  const language = languageFor(languagePath);
  const hasHunks = lines.some((line) => line.startsWith("@@"));
  return hasHunks
    ? buildHunkRows(lines, language)
    : buildPlainRows(lines, language);
}

export function DiffView({ diff, path }: { diff: string; path?: string }) {
  const { rows, isNew } = useMemo(() => buildDiff(diff, path), [diff, path]);
  if (rows.length === 0) return null;
  return (
    <div className={cn("diff-view", isNew && "is-new")}>
      <div className="diff-scroll">
        {rows.map((row, index) =>
          row.kind === "hunk" ? (
            <div className="diff-hunk" key={index}>
              {row.text}
            </div>
          ) : row.kind === "meta" ? (
            <div className="diff-meta" key={index}>
              {row.text}
            </div>
          ) : (
            <div className={cn("diff-row", row.kind)} key={index}>
              <span className="diff-num">{row.num ?? ""}</span>
              <code
                className="diff-code"
                dangerouslySetInnerHTML={{ __html: row.html }}
              />
            </div>
          ),
        )}
      </div>
    </div>
  );
}

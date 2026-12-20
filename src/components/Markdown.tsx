import {
  isValidElement,
  memo,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import remarkBreaks from "remark-breaks";
import rehypeHighlight from "rehype-highlight";
import rehypeKatex from "rehype-katex";
import rehypeRaw from "rehype-raw";
import rehypeSanitize from "rehype-sanitize";
import mermaid from "mermaid";
import { Check, Copy, ExternalLink, ShieldAlert } from "lucide-react";
import { openExternal } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { cn } from "../lib/utils";

function textOf(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join("");
  if (isValidElement(node)) {
    const props = node.props as { children?: ReactNode };
    return textOf(props.children);
  }
  return "";
}

function CodeBlock({
  language,
  code,
  streaming,
}: {
  language?: string;
  code: string;
  streaming?: boolean;
}) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };
  return (
    <div className="code-block">
      <div className="code-head">
        <span>{language || "text"}</span>
        <button type="button" onClick={copy} aria-label={t("common.copy")}>
          {copied ? <Check size={12} /> : <Copy size={12} />}
          {copied ? t("common.copied") : t("common.copy")}
        </button>
      </div>
      <div className="code-scroll">
        <pre>
          <code className={language ? `language-${language}` : undefined}>
            {code}
          </code>
        </pre>
      </div>
      {streaming ? null : null}
    </div>
  );
}

let mermaidReady = false;

function ensureMermaid(theme: string) {
  if (!mermaidReady) {
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      theme: theme === "light" ? "neutral" : "dark",
      fontFamily:
        '"Inter Variable", "Inter", "Segoe UI", system-ui, sans-serif',
      flowchart: { curve: "basis", htmlLabels: false },
      themeVariables: {
        background: "transparent",
        primaryColor: theme === "light" ? "#f1f1ee" : "#17171a",
        primaryTextColor: theme === "light" ? "#111110" : "#f1f1ee",
        primaryBorderColor: theme === "light" ? "#d2d2cc" : "#2c2c31",
        lineColor: theme === "light" ? "#92928c" : "#696966",
        secondaryColor: theme === "light" ? "#e9e9e5" : "#202024",
        tertiaryColor: theme === "light" ? "#f7f7f5" : "#0d0d0e",
        fontSize: "12px",
      },
    });
    mermaidReady = true;
  } else {
    mermaid.initialize({ theme: theme === "light" ? "neutral" : "dark" });
  }
}

function Mermaid({ chart, streaming }: { chart: string; streaming?: boolean }) {
  const id = useId().replace(/:/g, "");
  const [svg, setSvg] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [mode, setMode] = useState(
    document.documentElement.dataset.theme === "light" ? "light" : "dark",
  );
  const timer = useRef<number | null>(null);

  useEffect(() => {
    const root = document.documentElement;
    const observer = new MutationObserver(() => {
      setMode(root.dataset.theme === "light" ? "light" : "dark");
    });
    observer.observe(root, { attributes: true, attributeFilter: ["data-theme"] });
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (streaming) return;
    let cancelled = false;
    const run = async () => {
      try {
        ensureMermaid(mode);
        const result = await mermaid.render(`flux-mermaid-${id}`, chart.trim());
        if (!cancelled) {
          setSvg(result.svg);
          setError(null);
        }
      } catch (err) {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : String(err));
          setSvg("");
        }
      }
    };
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(run, 160);
    return () => {
      cancelled = true;
      if (timer.current) window.clearTimeout(timer.current);
    };
  }, [chart, id, mode, streaming]);

  if (streaming) {
    return <CodeBlock language="mermaid" code={chart} streaming />;
  }

  if (error) {
    return (
      <div className="tool-card is-open">
        <div className="permission-head">
          <ShieldAlert size={14} />
          Mermaid
        </div>
        <div className="tool-body">
          <pre>{chart}</pre>
          <p className="field-error">{error}</p>
        </div>
      </div>
    );
  }

  return (
    <div
      className="mermaid-block"
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}

function CodeRenderer({
  className,
  children,
  streaming,
}: {
  className?: string;
  children?: ReactNode;
  streaming?: boolean;
}) {
  const match = /language-([\w-]+)/.exec(className ?? "");
  const language = match?.[1];
  const code = textOf(children).replace(/\n$/, "");
  if (language === "mermaid") {
    return <Mermaid chart={code} streaming={streaming} />;
  }
  return <CodeBlock language={language} code={code} streaming={streaming} />;
}

export const Markdown = memo(function Markdown({
  children,
  streaming,
  className,
}: {
  children: string;
  streaming?: boolean;
  className?: string;
}) {
  const { t } = useI18n();
  const components = useMemo(
    () => ({
      pre({ children }: { children?: ReactNode }) {
        const child = Array.isArray(children) ? children[0] : children;
        if (isValidElement(child)) {
          const props = child.props as {
            className?: string;
            children?: ReactNode;
          };
          return (
            <CodeRenderer
              className={props.className}
              streaming={streaming}
            >
              {props.children}
            </CodeRenderer>
          );
        }
        return <pre>{children}</pre>;
      },
      code({ children }: { children?: ReactNode }) {
        return <code>{children}</code>;
      },
      a({
        href,
        children,
      }: {
        href?: string;
        children?: ReactNode;
      }) {
        const external = !!href && /^https?:\/\//i.test(href);
        return (
          <a
            href={href}
            onClick={(event) => {
              event.preventDefault();
              if (!href) return;
              if (external) {
                void openExternal(href);
              } else if (/^file:\/\//i.test(href)) {
                void openExternal(href);
              }
            }}
            title={external ? href : undefined}
          >
            {children}
            {external ? (
              <ExternalLink
                size={10}
                style={{ display: "inline", marginLeft: 3, verticalAlign: "0" }}
              />
            ) : null}
          </a>
        );
      },
      img({ src, alt }: { src?: string; alt?: string }) {
        if (!src) return null;
        return <img src={src} alt={alt ?? ""} loading="lazy" />;
      },
      table({ children }: { children?: ReactNode }) {
        return (
          <div className="md-table-wrap">
            <table>{children}</table>
          </div>
        );
      },
    }),
    [streaming, t],
  );

  return (
    <div className={cn("md", className)}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm, remarkMath, remarkBreaks]}
        rehypePlugins={[
          rehypeRaw,
          rehypeSanitize,
          rehypeHighlight,
          rehypeKatex,
        ]}
        components={components}
      >
        {children}
      </ReactMarkdown>
    </div>
  );
});

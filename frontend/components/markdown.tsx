"use client";

import "remark-github-blockquote-alert/alert.css";
import ReactMarkdown from "react-markdown";
import rehypeRaw from "rehype-raw";
import rehypeSanitize from "rehype-sanitize";
import remarkGithubBlockquoteAlert from "remark-github-blockquote-alert";
import remarkGfm from "remark-gfm";

const GITHUB_IMAGE_HOSTS = new Set([
  "github.com",
  "media.githubusercontent.com",
  "raw.githubusercontent.com",
  "user-images.githubusercontent.com",
]);

function isAllowedImageHost(hostname: string): boolean {
  return (
    hostname === "huggingface.co" ||
    hostname.endsWith(".huggingface.co") ||
    GITHUB_IMAGE_HOSTS.has(hostname)
  );
}

/** Resolve README images without allowing arbitrary remote hosts or SVG data. */
function resolveImage(src: string, repo?: string | null): string | null {
  if (/^data:image\/(?:png|jpe?g|gif|webp);base64,/i.test(src)) {
    return src;
  }
  if (!repo) return null;

  let url: URL;
  try {
    if (src.startsWith("//")) {
      url = new URL(`https:${src}`);
    } else if (/^https?:\/\//i.test(src)) {
      url = new URL(src);
    } else {
      const clean = src.replace(/^\.\//, "").replace(/^\//, "");
      if (clean.split("/").includes("..")) return null;
      url = new URL(`https://huggingface.co/${repo}/resolve/main/${clean}`);
    }
  } catch {
    return null;
  }

  if (url.protocol !== "https:" || !isAllowedImageHost(url.hostname)) {
    return null;
  }
  return url.toString();
}

export default function Markdown({ source, repo }: { source: string; repo?: string | null }) {
  // The detail pane already shows the model title, so a leading README H1
  // would duplicate it. Raw HTML is parsed and then sanitized before render.
  const text = source.replace(/^\s*#\s+[^\n]+\n?/, "");
  return (
    <div className="text-sm leading-relaxed text-muted-foreground [&_a]:text-primary [&_a]:underline [&_code]:rounded [&_code]:bg-muted [&_code]:px-1 [&_h1]:mb-2 [&_h1]:text-lg [&_h1]:font-semibold [&_h1]:text-foreground [&_h2]:mb-2 [&_h2]:text-base [&_h2]:font-semibold [&_h2]:text-foreground [&_h3]:mb-1 [&_h3]:font-semibold [&_h3]:text-foreground [&_img]:my-3 [&_img]:max-w-full [&_img]:rounded-md [&_li]:ml-5 [&_li]:list-disc [&_p]:mb-3 [&_pre]:mb-4 [&_pre]:overflow-x-auto [&_pre]:rounded-md [&_pre]:bg-muted [&_pre]:p-4 [&_pre]:leading-relaxed [&_pre_code]:bg-transparent [&_table]:mb-3 [&_td]:border [&_td]:px-2 [&_td]:py-1 [&_th]:border [&_th]:px-2 [&_th]:py-1">
      <ReactMarkdown
        remarkPlugins={[remarkGfm, remarkGithubBlockquoteAlert]}
        rehypePlugins={[rehypeRaw, rehypeSanitize]}
        components={{
          img: ({ src, alt, ...props }) => {
            const resolved = typeof src === "string" ? resolveImage(src, repo) : null;
            if (!resolved) return null;
            return (
              // eslint-disable-next-line @next/next/no-img-element
              <img src={resolved} alt={alt ?? ""} {...props} />
            );
          },
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}

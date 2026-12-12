// What VitePress does to the Markdown of the docs, redone for Starlight:
// - drops the first `# ` heading (Starlight renders the title itself);
// - turns relative `.md` links into routes (`getting-started.md` -> `/guide/getting-started/`);
// - sends links to other files of the repository to GitHub (the same `repoLink` as the VitePress site);
// - turns GitHub alerts (`> [!TIP]`) into Starlight asides (the syntax both VitePress and GitHub render).
import { posix, relative } from "node:path";
import type { Root, Blockquote, Paragraph } from "mdast";
import { visit, SKIP } from "unist-util-visit";
import { repoFilesOnDisk, repoLink } from "../../site/.vitepress/repo-links";

const ALERT = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\s*/;
const ASIDE: Record<string, string> = {
  NOTE: "note",
  TIP: "tip",
  IMPORTANT: "note",
  WARNING: "caution",
  CAUTION: "danger",
};

export function remarkVitePress({ repoRoot, base }: { repoRoot: string; base: string }) {
  const files = repoFilesOnDisk(repoRoot);
  const prefix = base.replace(/\/$/, "");
  return (tree: Root, file: { path?: string }) => {
    if (!file.path) return;
    const page = relative(posix.join(repoRoot, "docs"), file.path).split("\\").join("/");
    if (page.startsWith("..")) return;
    const first = tree.children.findIndex((n) => n.type === "heading" && n.depth === 1);
    if (first !== -1) tree.children.splice(first, 1);

    visit(tree, "link", (link) => {
      const href = repoLink(link.url, page, files);
      if (href !== link.url || /^[a-z]+:|^\/|^#/i.test(href)) {
        link.url = href;
        return;
      }
      const [target, hash = ""] = href.split("#");
      if (!target?.endsWith(".md")) return;
      const path = posix.normalize(posix.join(posix.dirname(page), target));
      const route = path.replace(/\.md$/, "").replace(/(^|\/)(README|index)$/i, "");
      link.url = `${prefix}/${route}${route ? "/" : ""}${hash ? `#${hash}` : ""}`;
    });

    visit(tree, "blockquote", (quote: Blockquote, index, parent) => {
      const para = quote.children[0] as Paragraph | undefined;
      const text = para?.children[0];
      if (!parent || index === undefined || text?.type !== "text") return;
      const found = ALERT.exec(text.value);
      if (!found) return;
      text.value = text.value.slice(found[0].length).replace(/^\n/, "");
      // Starlight's own aside markup, as raw HTML around the content (its remark-asides runs before
      // this plugin, and `data.hName` on the quote was dropped): the same classes, so the same CSS.
      const kind = ASIDE[found[1]!]!;
      parent.children.splice(
        index,
        1,
        { type: "html", value: `<aside class="starlight-aside starlight-aside--${kind}"><p class="starlight-aside__title">${found[1]}</p><div class="starlight-aside__content">` },
        ...quote.children,
        { type: "html", value: "</div></aside>" },
      );
      return [SKIP, index + quote.children.length + 2];
    });
  };
}

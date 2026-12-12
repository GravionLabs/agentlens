// The pages stay where they are (`docs/` of the repository, outside `src/content/docs`): a content
// collection with a `glob` loader reads them, and VitePress front matter is mapped to Starlight's.
import { readFileSync } from "node:fs";
import { defineCollection } from "astro:content";
import { glob } from "astro/loaders";
import type { Loader } from "astro/loaders";
import { docsSchema } from "@astrojs/starlight/schema";
import { z } from "astro/zod";
import { fromVitePress } from "./vitepress-frontmatter";

const pages = glob({
  base: "../docs",
  // As `srcExclude` of the VitePress config.
  pattern: ["**/*.md", "!adr/**", "!STYLEGUIDE.md"],
  // `guide/README.md` is the home of the guide, as the `rewrites` of the VitePress config.
  generateId: ({ entry }) =>
    entry.replace(/\.md$/, "").replace(/(^|\/)(README|index)$/i, "") || "index",
});

/** The glob loader, with the front matter of each page translated before it is validated. */
const vitePressDocs: Loader = {
  name: "vitepress-docs",
  load: (context) =>
    pages.load({
      ...context,
      parseData: (props) =>
        context.parseData({
          ...props,
          data: fromVitePress(props.data, readFileSync(props.filePath!, "utf8")),
        }),
    }),
};

export const collections = {
  docs: defineCollection({
    loader: vitePressDocs,
    schema: docsSchema({
      extend: z.object({
        vpHero: z
          .object({
            name: z.string().optional(),
            text: z.string().optional(),
            tagline: z.string().optional(),
          })
          .optional(),
        features: z.array(z.object({ title: z.string(), details: z.string() })).optional(),
      }),
    }),
  }),
};

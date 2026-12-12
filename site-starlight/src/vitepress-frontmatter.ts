// VitePress front matter -> Starlight front matter. VitePress takes the title from the first `# `
// heading; Starlight needs `title` and renders it itself (the heading is dropped by remark-vitepress).
type Data = Record<string, unknown>;
interface VpAction {
  theme?: "brand" | "alt";
  text: string;
  link: string;
}
interface VpHero {
  name?: string;
  text?: string;
  tagline?: string;
  actions?: VpAction[];
}

export function fromVitePress(data: Data, source: string): Data {
  const heading = /^#\s+(.+)$/m.exec(source.replace(/^---[\s\S]*?---/, ""))?.[1]?.trim();
  if (data["layout"] !== "home") {
    return { ...data, title: data["title"] ?? heading ?? "Untitled" };
  }
  const hero = (data["hero"] ?? {}) as VpHero;
  const { layout: _layout, hero: _hero, ...rest } = data;
  return {
    ...rest,
    title: data["title"] ?? hero.name ?? "Home",
    template: "splash",
    tableOfContents: false,
    editUrl: false,
    pagefind: true,
    hero: {
      title: hero.name,
      tagline: hero.tagline,
      actions: (hero.actions ?? []).map((a) => ({
        text: a.text,
        link: a.link,
        variant: a.theme === "brand" ? "primary" : "secondary",
      })),
    },
    vpHero: { name: hero.name, text: hero.text, tagline: hero.tagline },
  };
}

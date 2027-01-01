import { defineCollection } from "astro:content";
import { z } from "astro/zod";
import { glob } from "astro/loaders";

const docs = defineCollection({
  loader: glob({ base: "./src/content/docs", pattern: "**/*.{md,mdx}" }),
  schema: z.object({
    title: z.string().min(1),
    description: z.string().min(1),
    reviewedAt: z.string().regex(/^[a-f0-9]{40}([a-f0-9]{24})?$/),
    sources: z.array(z.string().regex(/^[a-zA-Z0-9_./-]+$/)).min(1),
    order: z.number().int().default(100),
  }),
});

export const collections = { docs };

import { defineConfig } from "vite";
import { resolve } from "node:path";

// Content script нь ES module байж болохгүй тул IIFE болгон тусад нь build хийнэ.
export default defineConfig({
  build: {
    outDir: "dist",
    emptyOutDir: false,
    target: "chrome116",
    lib: {
      entry: resolve(import.meta.dirname, "src/content.ts"),
      name: "mdaContent",
      formats: ["iife"],
      fileName: () => "content.js",
    },
  },
});

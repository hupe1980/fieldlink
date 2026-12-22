import { createFileRoute } from "@tanstack/react-router";
import { Gallery } from "../../dev/Gallery";
import { parseScheme } from "../../ui/scheme";

/** The scheme the gallery shows: absent for the system's. */
export type GallerySearch = { theme?: "light" | "dark" };

export const Route = createFileRoute("/dev/gallery")({
  validateSearch: (search: Record<string, unknown>): GallerySearch => {
    const theme = parseScheme(search.theme);
    return theme === "system" ? {} : { theme };
  },
  component: Gallery,
});

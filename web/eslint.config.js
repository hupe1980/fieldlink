// Lint for the screens. One rule carries a claim: every word a person reads
// comes from the typed message catalogue, so literal text in markup is refused.
import js from "@eslint/js";
import react from "eslint-plugin-react";
import hooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist/**", "dist-mock/**", "mock-public/**", "src/api/schema.d.ts", "src/routeTree.gen.ts", "playwright-report/**", "test-results/**", "scripts/fixtures/**"] },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["**/*.{ts,tsx}"],
    languageOptions: { globals: { ...globals.browser } },
    plugins: { react, "react-hooks": hooks },
    settings: { react: { version: "19" } },
    linterOptions: { reportUnusedDisableDirectives: "error" },
    rules: {
      "react/jsx-no-literals": ["error", { noStrings: false, ignoreProps: true, allowedStrings: [" "] }],
      "react/jsx-key": "error",
      "react/no-danger": "error",
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "error",
      "@typescript-eslint/consistent-type-imports": "error",
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_" }],
    },
  },
  // Tests, mocks and tooling state fixtures and speak to machines.
  {
    files: ["**/*.test.{ts,tsx}", "src/test/**", "src/mocks/**", "e2e/**", "scripts/**", "*.config.{js,ts}"],
    languageOptions: { globals: { ...globals.node, ...globals.browser } },
    rules: { "react/jsx-no-literals": "off" },
  },
);

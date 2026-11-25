// ESLint for Hearth's browser JavaScript: static/*.js, the widgets bundled from
// static/widgets/*.js (see build.rs), and the inline scripts in templates/*.html.
// The files are classic scripts that share a few globals, not modules.
import js from "@eslint/js";
import html from "eslint-plugin-html";
import globals from "globals";

export default [
  { ignores: ["static/vendor/**", "target/**", "data/**", "node_modules/**", ".claude/**", ".github/**"] },

  js.configs.recommended,

  {
    files: ["static/**/*.js", "templates/**/*.html"],
    plugins: { html },
    languageOptions: {
      ecmaVersion: "latest",
      sourceType: "script",
      globals: {
        ...globals.browser,
        Hearth: "readonly", // static/hearth.js
        GridStack: "readonly", // static/vendor/gridstack.js
      },
    },
    linterOptions: { reportUnusedDisableDirectives: "error" },
    rules: {
      eqeqeq: ["error", "smart"],
      "no-var": "error",
      "prefer-const": "error",
      "no-eval": "error",
      "no-implied-eval": "error",
      "no-new-func": "error",
      "no-script-url": "error",
      "no-throw-literal": "error",
      "no-return-assign": ["error", "except-parens"],
      "no-self-compare": "error",
      "no-sequences": "error",
      "no-unmodified-loop-condition": "error",
      "no-unused-expressions": ["error", { allowShortCircuit: true, allowTernary: true }],
      "no-useless-concat": "error",
      "no-useless-return": "error",
      "no-promise-executor-return": "error",
      "no-constructor-return": "error",
      "no-template-curly-in-string": "error",
      "no-unreachable-loop": "error",
      "no-shadow": ["error", { builtinGlobals: false, hoist: "functions" }],
      // Closures may refer to later declarations; only same-scope use before definition is a bug.
      "no-use-before-define": ["error", { functions: false, classes: true, variables: false }],
      "no-empty": ["error", { allowEmptyCatch: true }],
      "no-unused-vars": ["error", { args: "after-used", caughtErrors: "none", ignoreRestSiblings: true }],
      "object-shorthand": ["error", "always", { avoidQuotes: true }],
      "prefer-arrow-callback": ["error", { allowNamedFunctions: true }],
      "prefer-rest-params": "error",
      "prefer-spread": "error",
      "no-console": ["error", { allow: ["warn", "error"] }],
      strict: ["error", "global"],
    },
  },

  // hearth.js defines the shared Hearth global.
  { files: ["static/hearth.js"], languageOptions: { globals: { Hearth: "off" } } },

  // Widgets are bundled into one script after _registry.js, whose "use strict" covers them all.
  { files: ["static/widgets/*.js"], ignores: ["static/widgets/_registry.js"], rules: { strict: "off" } },

  // Inline scripts in templates are small and run as they are.
  { files: ["templates/**/*.html"], rules: { strict: "off" } },

  // The config itself is an ES module run by Node.
  { files: ["eslint.config.js"], languageOptions: { sourceType: "module", globals: globals.node } },
];

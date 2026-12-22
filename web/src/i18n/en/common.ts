import type { common as source } from "../de/common";

export const common: typeof source = {
  app: {
    name: "fieldlink",
    skip: "Skip to content",
    loading: "Loading …",
    back: "Back",
    close: "Close",
  },
  undo: {
    action: "Undo",
    region: "Notifications",
    failed: "{sentence} It is back.",
  },
  error: {
    title: "That did not work",
    offline: "fieldlink is not answering right now. Check the connection and try again.",
    unknown: "Something went wrong. Try again.",
    retry: "Try again",
    notFoundTitle: "This does not exist",
    notFound: "There is nothing at this address (any more).",
    home: "To the inbox",
  },
};

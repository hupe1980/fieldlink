import { setupWorker } from "msw/browser";
import { scenario, world } from "./db";
import { handlers } from "./handlers";
import { seedStatements } from "./money";

export const worker = setupWorker(...handlers);

// The scenario `money` starts an empty world with four weeks of statements.
if (scenario() === "money" && world.db.jobs.length === 0) seedStatements();

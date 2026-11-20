import { createFileRoute, redirect } from "@tanstack/react-router";
import { takeLinkKey } from "../api/link";
import { FirmFrame } from "../firm/FirmFrame";
import { admit } from "../firm/queries";

export const Route = createFileRoute("/f")({
  beforeLoad: ({ location }) => {
    const taken = takeLinkKey("firm");
    admit();
    // The router still holds the address with the key: it goes to the one without.
    if (taken) throw redirect({ to: location.pathname, search: location.search, replace: true } as Parameters<typeof redirect>[0]);
  },
  component: FirmFrame,
});

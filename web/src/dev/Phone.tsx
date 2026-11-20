import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { useT } from "../i18n";
import { Page } from "../ui/Page";
import { ErrorState } from "../ui/states";
import { devKey, WIDE } from "./DevBar";

/**
 * Einsatz in a frame of a phone's size, for a wide screen. The frame holds the
 * real page under its own address, opened with a development key for Jonas
 * Keller; on a narrow screen the window itself is the phone.
 */
export function Phone() {
  const t = useT();
  // One key per look at this page: a new one would end the one the frame is using.
  const key = useQuery({ queryKey: ["dev", "monteur-key"], queryFn: () => devKey("monteur"), staleTime: Infinity, gcTime: 0 });
  const address = key.data ? `/einsatz#${key.data}` : null;
  useEffect(() => {
    if (address && !window.matchMedia(WIDE).matches) location.replace(address);
  }, [address]);
  return (
    <Page title={t("dev.phoneTitle")} lead={t("dev.phoneLead")}>
      {key.error ? <ErrorState error={key.error} onRetry={() => void key.refetch()} /> : null}
      {address ? (
        <>
          <iframe className="phone" title={t("dev.phoneFrame")} src={address} allow="camera" />
          <p className="faint">
            <a href={address}>{t("dev.phoneOpen")}</a>
          </p>
        </>
      ) : null}
    </Page>
  );
}

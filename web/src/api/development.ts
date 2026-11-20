// Whether this browser has seen the service in development mode. The mark
// spares every page a probe in production: without it nothing asks.
const MARK = "fieldlink.development";

export const sawDevelopment = (): boolean => {
  try {
    return localStorage.getItem(MARK) === "1";
  } catch {
    return false;
  }
};

export const markDevelopment = (on: boolean) => {
  try {
    if (on) localStorage.setItem(MARK, "1");
    else localStorage.removeItem(MARK);
  } catch {
    /* the mark is a convenience */
  }
};

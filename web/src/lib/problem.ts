/**
 * One sentence for the screen, with the whole error in the console.
 *
 * The core writes in plain words, so the sentence is the part before the first colon. Anything
 * unexpected becomes a sentence about the server rather than a code on screen.
 */
export function plainProblem(e: unknown): string {
  const raw = e instanceof Error ? e.message : String(e);
  console.warn("problem:", raw);
  const text = raw.replace(/^.*?reason=/, "").trim();
  const head = text.split(": ")[0] ?? text;
  if (head.startsWith("could not reach the server")) {
    return "Could not reach that server. Check the address, or try again in a moment.";
  }
  if (head.startsWith("that server address is not allowed")) {
    return "That address points at a private network, so the app will not connect to it.";
  }
  if (head.startsWith("that address is not a valid web address")) {
    return "That does not look like a web address.";
  }
  if (head.startsWith("the server took too long")) {
    return "That server took too long to answer. Try again.";
  }
  if (head.startsWith("the server redirected")) {
    return "The server redirected somewhere this app will not follow.";
  }
  if (head === "") {
    return "Something went wrong. The console has the detail.";
  }
  return head.charAt(0).toUpperCase() + head.slice(1);
}

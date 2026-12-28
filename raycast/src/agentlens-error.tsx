import { Action, ActionPanel, Detail, Icon, openExtensionPreferences } from "@raycast/api";
import type { ReactNode } from "react";
import { describeError, DOWNLOAD_URL, errorMarkdown, RELEASE_URL } from "./agentlens";

/** The error view of every command: what went wrong, the stderr text and where to get AgentLens. */
export function AgentlensErrorView({ error }: { error: unknown }) {
  return (
    <Detail markdown={errorMarkdown(error)} actions={<AgentlensErrorActions error={error} />} />
  );
}

/** The actions of the error view, for a list item that shows an error. */
export function AgentlensErrorActions({
  error,
  children,
}: {
  error: unknown;
  /** Actions of the surface, after those of the error. */
  children?: ReactNode;
}) {
  const { title, message, stderr } = describeError(error);
  return (
    <ActionPanel>
      <Action.OpenInBrowser title="Open Latest Release" url={RELEASE_URL} />
      <Action.OpenInBrowser title="Open Download Page" url={DOWNLOAD_URL} />
      <Action
        title="Open Extension Preferences"
        icon={Icon.Gear}
        onAction={openExtensionPreferences}
      />
      <Action.CopyToClipboard
        title="Copy Error"
        content={[title, message, stderr].filter(Boolean).join("\n\n")}
      />
      {children}
    </ActionPanel>
  );
}

import { Action, ActionPanel, Icon, List } from "@raycast/api";
import { useCachedPromise, usePromise } from "@raycast/utils";
import { useMemo, useState } from "react";
import { describeError, errorMarkdown, runAgentlens } from "./agentlens";
import { AgentlensErrorActions } from "./agentlens-error";
import { lookupProjects, type Project } from "./projects";
import {
  filterBySource,
  githubIssueUrl,
  isPeriod,
  type Period,
  PERIODS,
  type SessionItem,
  sessionItem,
  sinceArgument,
  sourcesOf,
} from "./sessions";
import type { SourceId } from "./types";

export default function Command() {
  // Unknown until the dropdown reports the stored period; nothing runs before.
  const [period, setPeriod] = useState<Period>();
  const [source, setSource] = useState<SourceId | null>(null);
  // Only this report is cached; the arguments are part of the key, so a day has its own "today".
  const { data, error, isLoading } = useCachedPromise(
    (since: string) => runAgentlens(["cost", "--by", "session", "--since", since]),
    [sinceArgument(period ?? "today", new Date())],
    { execute: period !== undefined },
  );

  // `sessions` is absent when the period has none.
  // Without a period, `data` could be the cached report of another one.
  const sessions = useMemo(
    () => (period && data ? (data.sessions ?? []) : undefined),
    [period, data],
  );
  const projects = useMemo(
    () => [...new Set(sessions?.flatMap((session) => session.project ?? []))],
    [sessions],
  );
  const lookup = usePromise(lookupProjects, [projects]);

  const filtered = filterBySource(sessions ?? [], source);
  const sources = sourcesOf(sessions ?? []);

  return (
    <List
      isLoading={period === undefined || isLoading}
      isShowingDetail={Boolean(error) || Boolean(sessions?.length)}
      searchBarPlaceholder="Search by project or issue"
      searchBarAccessory={
        <List.Dropdown
          tooltip="Period"
          storeValue
          onChange={(value) => {
            if (isPeriod(value)) setPeriod(value);
          }}
        >
          {Object.entries(PERIODS).map(([value, { title }]) => (
            <List.Dropdown.Item key={value} value={value} title={title} />
          ))}
        </List.Dropdown>
      }
    >
      {error ? (
        // A list item, not the error view: the dropdown stays, so another period can be chosen.
        <List.Item
          title={describeError(error).title}
          icon={Icon.Warning}
          detail={<List.Item.Detail markdown={errorMarkdown(error)} />}
          actions={<AgentlensErrorActions error={error} />}
        />
      ) : sessions?.length ? (
        <List.Section
          title={`${PERIODS[period ?? "today"].title} · ${filtered.source ?? "All sources"}`}
        >
          {filtered.sessions.map((session) => {
            const item = sessionItem(session);
            return (
              <SessionListItem
                key={item.id}
                item={item}
                project={item.project ? lookup.data?.get(item.project) : undefined}
                sources={sources}
                activeSource={filtered.source}
                onFilter={setSource}
              />
            );
          })}
        </List.Section>
      ) : (
        sessions && <List.EmptyView title={PERIODS[period ?? "today"].empty} />
      )}
    </List>
  );
}

function SessionListItem({
  item,
  project,
  sources,
  activeSource,
  onFilter,
}: {
  item: SessionItem;
  project: Project | undefined;
  sources: SourceId[];
  activeSource: SourceId | null;
  onFilter: (source: SourceId | null) => void;
}) {
  const issueUrl = project?.remote ? githubIssueUrl(project.remote, item.issue) : undefined;

  return (
    <List.Item
      id={item.id}
      title={item.title}
      keywords={item.keywords}
      accessories={item.accessories.map((text) => ({ text }))}
      detail={
        <List.Item.Detail
          metadata={
            <List.Item.Detail.Metadata>
              {item.details.map(({ label, value }) => (
                <List.Item.Detail.Metadata.Label key={label} title={label} text={value} />
              ))}
            </List.Item.Detail.Metadata>
          }
        />
      }
      actions={
        // No action opens the desktop application: it has no deep link.
        <ActionPanel>
          <Action.CopyToClipboard title="Copy Session ID" content={item.session} />
          {item.project && project?.exists && (
            <Action.Open title="Open Project Folder" icon={Icon.Folder} target={item.project} />
          )}
          {issueUrl && <Action.OpenInBrowser title="Open Issue on GitHub" url={issueUrl} />}
          <ActionPanel.Submenu title="Filter by Source" icon={Icon.Filter}>
            {[null, ...sources].map((source) => (
              <Action
                key={source ?? ""}
                title={source ?? "All"}
                icon={source === activeSource ? Icon.Checkmark : Icon.Circle}
                onAction={() => onFilter(source)}
              />
            ))}
          </ActionPanel.Submenu>
        </ActionPanel>
      }
    />
  );
}

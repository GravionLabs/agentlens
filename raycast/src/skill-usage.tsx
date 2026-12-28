import { Action, ActionPanel, Icon, List } from "@raycast/api";
import { useCachedPromise } from "@raycast/utils";
import { useState } from "react";
import { describeError, errorMarkdown, runAgentlens } from "./agentlens";
import { AgentlensErrorActions } from "./agentlens-error";
import {
  type Filters,
  filterOptions,
  isPeriod,
  type ListEntry,
  NO_FILTERS,
  type Period,
  PERIODS,
  sectionTitle,
  skillsArguments,
  unusedArguments,
  unusedEntry,
  usedSkills,
} from "./skills";
import type { Reports } from "./types";

/** One report; the arguments are the key of the cache. The two commands run side by side. */
function useReport<Command extends keyof Reports>(args: [Command, ...string[]], execute: boolean) {
  return useCachedPromise((...current: [Command, ...string[]]) => runAgentlens(current), args, {
    execute,
  });
}

export default function Command() {
  // Unknown until the dropdown reports the stored period; nothing runs before.
  const [period, setPeriod] = useState<Period>();
  const [filters, setFilters] = useState<Filters>(NO_FILTERS);
  const ready = period !== undefined;
  const filtered = filters.source !== null || filters.project !== null;

  // The unfiltered reports also say which sources and projects there are to choose from.
  const allSkills = useReport(skillsArguments(period ?? "7d", NO_FILTERS), ready);
  const allUnused = useReport(unusedArguments(period ?? "7d", NO_FILTERS), ready);
  const someSkills = useReport(skillsArguments(period ?? "7d", filters), ready && filtered);
  const someUnused = useReport(unusedArguments(period ?? "7d", filters), ready && filtered);
  const skills = filtered ? someSkills : allSkills;
  const unused = filtered ? someUnused : allUnused;

  // Without a period, `data` could be the cached report of another one.
  const used = ready && skills.data ? usedSkills(skills.data.skills) : undefined;
  const idle = ready && unused.data ? unused.data.items.map(unusedEntry) : undefined;
  const options = filterOptions(allSkills.data?.skills ?? [], allUnused.data?.items ?? [], filters);

  const filterActions = (
    <>
      <FilterSubmenu
        title="Filter by Source"
        values={options.sources}
        active={filters.source}
        onSelect={(source) => setFilters({ ...filters, source })}
      />
      <FilterSubmenu
        title="Filter by Project"
        values={options.projects}
        active={filters.project}
        onSelect={(project) => setFilters({ ...filters, project })}
      />
    </>
  );

  return (
    <List
      isLoading={!ready || skills.isLoading || unused.isLoading}
      isShowingDetail={Boolean(skills.error || unused.error || used?.length || idle?.length)}
      searchBarPlaceholder="Search by name or project"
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
      <ReportSection
        title={sectionTitle("Skills", filters)}
        error={skills.error}
        entries={used}
        filterActions={filterActions}
      />
      <ReportSection
        title={sectionTitle("Unused", filters)}
        error={unused.error}
        entries={idle}
        filterActions={filterActions}
      />
      {used?.length === 0 && idle?.length === 0 && !skills.error && !unused.error && (
        <List.EmptyView
          title={sectionTitle("Nothing to show", filters)}
          description={PERIODS[period ?? "7d"].title}
          actions={<ActionPanel>{filterActions}</ActionPanel>}
        />
      )}
    </List>
  );
}

function ReportSection({
  title,
  error,
  entries,
  filterActions,
}: {
  title: string;
  error: Error | undefined;
  entries: ListEntry[] | undefined;
  filterActions: React.JSX.Element;
}) {
  if (error) {
    return (
      <List.Section title={title}>
        <List.Item
          id={`error:${title}`}
          title={describeError(error).title}
          icon={Icon.Warning}
          detail={<List.Item.Detail markdown={errorMarkdown(error)} />}
          actions={<AgentlensErrorActions error={error}>{filterActions}</AgentlensErrorActions>}
        />
      </List.Section>
    );
  }
  return (
    <List.Section title={title}>
      {entries?.map((entry) => (
        <List.Item
          key={entry.id}
          id={entry.id}
          title={entry.name}
          keywords={entry.keywords}
          accessories={entry.accessories.map((text) => ({ text }))}
          detail={
            <List.Item.Detail
              metadata={
                <List.Item.Detail.Metadata>
                  {entry.details.map(({ label, value }) => (
                    <List.Item.Detail.Metadata.Label key={label} title={label} text={value} />
                  ))}
                </List.Item.Detail.Metadata>
              }
            />
          }
          actions={
            // No action reveals a skill file: neither report has its path.
            <ActionPanel>
              <Action.CopyToClipboard title="Copy Name" content={entry.name} />
              {filterActions}
            </ActionPanel>
          }
        />
      ))}
    </List.Section>
  );
}

function FilterSubmenu<Value extends string>({
  title,
  values,
  active,
  onSelect,
}: {
  title: string;
  values: Value[];
  active: Value | null;
  onSelect: (value: Value | null) => void;
}) {
  return (
    <ActionPanel.Submenu title={title} icon={Icon.Filter}>
      {[null, ...values].map((value) => (
        <Action
          key={value ?? ""}
          title={value ?? "All"}
          icon={value === active ? Icon.Checkmark : Icon.Circle}
          onAction={() => onSelect(value)}
        />
      ))}
    </ActionPanel.Submenu>
  );
}

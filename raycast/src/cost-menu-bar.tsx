import { getApplications, Icon, launchCommand, LaunchType, MenuBarExtra, open } from "@raycast/api";
import { useCachedPromise, useCachedState } from "@raycast/utils";
import { describeError, DOWNLOAD_URL, runAgentlens } from "./agentlens";
import { costMenu, costRuns, type CostSnapshot, type Failure } from "./cost-menu";

const APP_BUNDLE_ID = "dev.gravionlabs.agentlens";

async function scan(): Promise<CostSnapshot> {
  const [todayArgs, weekArgs, monthArgs] = costRuns(new Date());
  const [today, week, month] = await Promise.all([
    runAgentlens(todayArgs),
    runAgentlens(weekArgs),
    runAgentlens(monthArgs),
  ]);
  return { today, week, month, updatedAt: Date.now() };
}

async function findApp() {
  const apps = await getApplications();
  return apps.find((app) => app.bundleId === APP_BUNDLE_ID)?.path;
}

export default function Command() {
  // Kept across launches: opening the menu must show that the figures are stale at once.
  const [failure, setFailure] = useCachedState<Failure>("cost-failure");
  const { data, isLoading, revalidate } = useCachedPromise(scan, [], {
    onData: () => setFailure(undefined),
    onError: (error) => setFailure(describeError(error)),
  });
  const app = useCachedPromise(findApp);
  const menu = costMenu(data, failure, new Date());

  return (
    <MenuBarExtra
      icon="icon.png"
      title={menu.title}
      tooltip="AgentLens Cost"
      isLoading={isLoading || app.isLoading}
    >
      {menu.stale && <MenuBarExtra.Item title={menu.stale} tooltip={menu.stale} />}
      {menu.error && (
        <MenuBarExtra.Section title={menu.error.title}>
          <MenuBarExtra.Item title={menu.error.message} tooltip={menu.error.message} />
          {menu.error.stderr && (
            <MenuBarExtra.Item title={menu.error.stderr} tooltip={menu.error.stderr} />
          )}
          <MenuBarExtra.Item title="Open Download Page" onAction={() => open(DOWNLOAD_URL)} />
        </MenuBarExtra.Section>
      )}
      <MenuBarExtra.Section>
        {menu.lines.map((line) => (
          <MenuBarExtra.Item key={line} title={line} />
        ))}
        {menu.updated && <MenuBarExtra.Item title={menu.updated} />}
      </MenuBarExtra.Section>
      <MenuBarExtra.Section>
        {app.data && (
          <MenuBarExtra.Item
            title="Open AgentLens"
            icon={Icon.AppWindow}
            onAction={() => open(app.data!)}
          />
        )}
        <MenuBarExtra.Item
          title="Sessions by Cost"
          icon={Icon.List}
          onAction={() =>
            launchCommand({ name: "sessions-by-cost", type: LaunchType.UserInitiated })
          }
        />
        <MenuBarExtra.Item
          title="Skill Usage"
          icon={Icon.Stars}
          onAction={() => launchCommand({ name: "skill-usage", type: LaunchType.UserInitiated })}
        />
        <MenuBarExtra.Item title="Refresh" icon={Icon.ArrowClockwise} onAction={revalidate} />
      </MenuBarExtra.Section>
    </MenuBarExtra>
  );
}

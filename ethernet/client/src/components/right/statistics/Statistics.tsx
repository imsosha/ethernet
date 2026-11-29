import {
  memo, useEffect, useMemo,
  useRef, useState,
} from '../../../lib/teact/teact';
import { getActions, withGlobal } from '../../../global';

import type {
  ApiChannelStatistics,
  ApiChat,
  ApiGroupStatistics,
  ApiMessage,
  ApiTypeStory,
} from '../../../api/types';

import ensureLovelyChart from '../../../lib/lovelyChartWithStyles';
import {
  selectChat,
  selectChatFullInfo,
  selectChatMessages,
  selectPeerStories,
  selectStatistics,
} from '../../../global/selectors';
import buildClassName from '../../../util/buildClassName';
import { callApi } from '../../../api/gramjs';
import { isGraph } from './helpers/isGraph';

import useOldLang from '../../../hooks/useOldLang';

import Island from '../../gili/layout/Island';
import Loading from '../../ui/Loading';
import StatisticsOverview from './StatisticsOverview';
import StatisticsRecentMessage from './StatisticsRecentMessage';
import StatisticsRecentStory from './StatisticsRecentStory';

import styles from './Statistics.module.scss';

const CHANNEL_GRAPHS_TITLES = {
  growthGraph: 'ChannelStats.Graph.Growth',
  followersGraph: 'ChannelStats.Graph.Followers',
  muteGraph: 'ChannelStats.Graph.Notifications',
  topHoursGraph: 'ChannelStats.Graph.ViewsByHours',
  viewsBySourceGraph: 'ChannelStats.Graph.ViewsBySource',
  newFollowersBySourceGraph: 'ChannelStats.Graph.NewFollowersBySource',
  languagesGraph: 'ChannelStats.Graph.Language',
  interactionsGraph: 'ChannelStats.Graph.Interactions',
  reactionsByEmotionGraph: 'ChannelStats.Graph.Reactions',
  storyInteractionsGraph: 'ChannelStats.Graph.Stories',
  storyReactionsByEmotionGraph: 'ChannelStats.Graph.StoriesReactions',
};
const CHANNEL_GRAPHS = Object.keys(CHANNEL_GRAPHS_TITLES) as (keyof ApiChannelStatistics)[];

const GROUP_GRAPHS_TITLES = {
  growthGraph: 'Stats.GroupGrowthTitle',
  membersGraph: 'Stats.GroupMembersTitle',
  languagesGraph: 'Stats.GroupLanguagesTitle',
  messagesGraph: 'Stats.GroupMessagesTitle',
  actionsGraph: 'Stats.GroupActionsTitle',
  topHoursGraph: 'Stats.GroupTopHoursTitle',
};
const GROUP_GRAPHS = Object.keys(GROUP_GRAPHS_TITLES) as (keyof ApiGroupStatistics)[];

export type OwnProps = {
  chatId: string;
  isActive?: boolean;
};

export type StateProps = {
  chat?: ApiChat;
  statistics: ApiChannelStatistics | ApiGroupStatistics;
  dcId?: number;
  isGroup: boolean;
  messagesById: Record<string, ApiMessage>;
  storiesById?: Record<string, ApiTypeStory>;
};

type GraphItemProps = {
  name: string;
  graph: any;
  title: string;
  dcId?: number;
};

const StatisticsGraphItem = memo(({
  name,
  graph,
  title,
  dcId,
}: GraphItemProps) => {
  const containerRef = useRef<HTMLDivElement>();
  const chartRef = useRef<any>();
  const lastRenderedKeyRef = useRef<string>();

  useEffect(() => {
    let isCancelled = false;
    let rafId: number | undefined;
    const currentKey = `${name}-${graph?.zoomToken || ''}-${graph?.columns?.length || 0}`;

    if (chartRef.current && lastRenderedKeyRef.current === currentKey) {
      return undefined;
    }

    const initChart = async () => {
      const LovelyChart = await ensureLovelyChart();
      if (isCancelled || !containerRef.current) return;

      // Ensure container has a real layout width > 0 before LovelyChart measures canvas dimensions
      if (containerRef.current.clientWidth === 0) {
        rafId = requestAnimationFrame(initChart);
        return;
      }

      const { zoomToken } = graph;
      try {
        if (chartRef.current) {
          try { chartRef.current.destroy(); } catch {}
          chartRef.current = undefined;
        }
        containerRef.current.innerHTML = '';
        chartRef.current = new LovelyChart(containerRef.current, {
          ...graph,
          title,
          onZoom: zoomToken
            ? (x: number) => callApi('fetchStatisticsAsyncGraph', { token: zoomToken, x, dcId })
            : undefined,
          zoomOutLabel: zoomToken ? 'Zoom Out' : undefined,
        });
        lastRenderedKeyRef.current = currentKey;
      } catch (err) {
        console.error('[Statistics] chart render error:', err);
      }
    };

    initChart();

    return () => {
      isCancelled = true;
      if (rafId) cancelAnimationFrame(rafId);
    };
  }, [name, graph, title, dcId]);

  useEffect(() => {
    return () => {
      if (chartRef.current) {
        try { chartRef.current.destroy(); } catch {}
        chartRef.current = undefined;
      }
    };
  }, []);

  return (
    <div ref={containerRef} data-stricterdom-ignore className={styles.graph} />
  );
});

const Statistics = ({
  chatId,
  chat,
  statistics,
  dcId,
  isGroup,
  messagesById,
  storiesById,
  isActive = true,
}: OwnProps & StateProps) => {
  const lang = useOldLang();
  const { loadStatistics, loadStatisticsAsyncGraph } = getActions();

  useEffect(() => {
    loadStatistics({ chatId, isGroup });
  }, [chatId, loadStatistics, isGroup]);

  const graphs = useMemo(() => {
    return isGroup ? GROUP_GRAPHS : CHANNEL_GRAPHS;
  }, [isGroup]);

  const graphTitles = useMemo(() => {
    return isGroup ? GROUP_GRAPHS_TITLES : CHANNEL_GRAPHS_TITLES;
  }, [isGroup]);

  // Load async graphs
  useEffect(() => {
    if (!statistics) {
      return;
    }

    graphs.forEach((name) => {
      const graph = statistics[name as keyof typeof statistics];
      if (!isGraph(graph)) {
        return;
      }
      const isAsync = graph.graphType === 'async';

      if (isAsync) {
        loadStatisticsAsyncGraph({
          name,
          chatId,
          token: graph.token,
          // Hardcode percentage for languages graph, since API does not return `percentage` flag
          isPercentage: name === 'languagesGraph',
        });
      }
    });
  }, [graphs, chatId, statistics, loadStatisticsAsyncGraph]);

  const hasAnyLoadedGraph = useMemo(() => {
    if (!statistics) return false;
    return graphs.some((name) => {
      const graph = statistics[name as keyof typeof statistics];
      return graph && isGraph(graph) && graph.graphType !== 'async' && graph.graphType !== 'error';
    });
  }, [graphs, statistics]);

  return (
    <div className={buildClassName(styles.root, 'panel-content custom-scroll', styles.ready)}>
      {statistics && (
        <Island>
          <StatisticsOverview
            statistics={statistics}
            type={isGroup ? 'group' : 'channel'}
            title={lang('StatisticOverview')}
          />
        </Island>
      )}

      {!hasAnyLoadedGraph && <Loading />}

      <div className={styles.graphContainer}>
        {graphs.map((graphName) => {
          const graph = statistics?.[graphName as keyof typeof statistics];
          if (!graph || !isGraph(graph) || graph.graphType === 'async' || graph.graphType === 'error') {
            return undefined;
          }
          const title = lang((graphTitles as Record<string, string>)[graphName]) || graphName;
          return (
            <StatisticsGraphItem
              key={graphName}
              name={graphName}
              graph={graph}
              title={title}
              dcId={dcId}
            />
          );
        })}
      </div>

      {Boolean((statistics as ApiChannelStatistics)?.recentPosts?.length) && (
        <Island className={styles.messages}>
          <h2 className={styles.messagesTitle}>{lang('ChannelStats.Recent.Header')}</h2>

          {(statistics as ApiChannelStatistics).recentPosts.map((postStatistic) => {
            if ('msgId' in postStatistic) {
              const message = messagesById[postStatistic.msgId];
              if (!message || !('content' in message)) return undefined;

              return (
                <StatisticsRecentMessage
                  key={`statistic_message_${postStatistic.msgId}`}
                  message={message}
                  postStatistic={postStatistic}
                />
              );
            }

            if ('storyId' in postStatistic && chat) {
              const story = storiesById?.[postStatistic.storyId];

              return (
                <StatisticsRecentStory
                  key={`statistic_story_${postStatistic.storyId}`}
                  chat={chat}
                  story={story}
                  postStatistic={postStatistic}
                />
              );
            }

            return undefined;
          })}
        </Island>
      )}
    </div>
  );
};

export default memo(withGlobal<OwnProps>(
  (global, { chatId }): Complete<StateProps> => {
    const statistics = selectStatistics(global, chatId);
    const chat = selectChat(global, chatId);
    const dcId = selectChatFullInfo(global, chatId)?.statisticsDcId;
    const isGroup = chat?.type === 'chatTypeSuperGroup';
    const messagesById = selectChatMessages(global, chatId);
    const storiesById = selectPeerStories(global, chatId)?.byId;

    return {
      statistics, dcId, isGroup, chat, messagesById, storiesById,
    };
  },
)(Statistics));

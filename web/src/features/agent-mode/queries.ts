import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { requestJson } from "@/api/core";

export type AgentMode = "single" | "multi";

const endpoint = "/api/settings/agent-mode";
const queryKey = ["system", "agent-mode"] as const;

export function useAgentMode() {
  return useQuery({
    queryKey,
    queryFn: ({ signal }) => requestJson<AgentMode>(endpoint, { signal }),
    refetchInterval: 15_000,
  });
}

export function useSetAgentMode() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (mode: AgentMode) => {
      await client.cancelQueries({ queryKey });
      return requestJson<AgentMode>(endpoint, { method: "PUT", body: mode });
    },
    onSuccess: (mode) => client.setQueryData(queryKey, mode),
  });
}

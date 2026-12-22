/**
 * Scheduled tasks: CRUD and execution schedule.
 */

import type {
  DeleteResponse,
  TaskDto,
  TaskListResponse,
  TaskRequest,
  TaskUpdateRequest,
} from "@/api/bindings";
import { requestJson } from "@/api/core";

export const tasksApi = {
  listTasks: (signal?: AbortSignal) => requestJson<TaskListResponse>("/api/tasks", { signal }),

  createTask: (request: TaskRequest) => requestJson<TaskDto>("/api/tasks", { method: "POST", body: request }),

  updateTask: (id: number, request: TaskUpdateRequest) =>
    requestJson<TaskDto>(`/api/tasks/${id}`, { method: "PATCH", body: request }),

  deleteTask: (id: number) => requestJson<DeleteResponse>(`/api/tasks/${id}`, { method: "DELETE", body: {} }),
};

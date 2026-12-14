import { inject, Injectable } from '@angular/core';
import { Observable } from 'rxjs';
import {
  AddBoardCardRequest,
  BoardCardPlacementDto,
  BoardColumnDto,
  BoardDetailDto,
  BoardSummaryDto,
  CreateBoardColumnRequest,
  CreateBoardRequest,
  MoveBoardCardRequest,
  MoveBoardCardResponse,
  ReorderBoardColumnsRequest,
  UpdateBoardColumnRequest,
  UpdateBoardRequest,
} from '../../../core/models/board.models';
import { ApiClientService } from '../../../core/services/api-client.service';

@Injectable({ providedIn: 'root' })
export class BoardsApiService {
  private readonly api = inject(ApiClientService);

  listGlobalBoards(): Observable<BoardSummaryDto[]> {
    return this.api.get<BoardSummaryDto[]>('/boards');
  }

  listProjectBoards(projectId: number): Observable<BoardSummaryDto[]> {
    return this.api.get<BoardSummaryDto[]>(`/projects/${projectId}/boards`);
  }

  getBoard(boardId: number): Observable<BoardDetailDto> {
    return this.api.get<BoardDetailDto>(`/boards/${boardId}`);
  }

  createBoard(projectId: number, payload: CreateBoardRequest): Observable<BoardSummaryDto> {
    return this.api.post<BoardSummaryDto>(`/projects/${projectId}/boards`, payload);
  }

  updateBoard(boardId: number, payload: UpdateBoardRequest): Observable<BoardSummaryDto> {
    return this.api.patch<BoardSummaryDto>(`/boards/${boardId}`, payload);
  }

  deleteBoard(boardId: number): Observable<void> {
    return this.api.delete<void>(`/boards/${boardId}`);
  }

  createColumn(boardId: number, payload: CreateBoardColumnRequest): Observable<BoardColumnDto> {
    return this.api.post<BoardColumnDto>(`/boards/${boardId}/columns`, payload);
  }

  updateColumn(
    boardId: number,
    columnId: number,
    payload: UpdateBoardColumnRequest,
  ): Observable<BoardColumnDto> {
    return this.api.patch<BoardColumnDto>(`/boards/${boardId}/columns/${columnId}`, payload);
  }

  deleteColumn(boardId: number, columnId: number): Observable<void> {
    return this.api.delete<void>(`/boards/${boardId}/columns/${columnId}`);
  }

  reorderColumns(boardId: number, columnIds: number[]): Observable<BoardColumnDto[]> {
    const body: ReorderBoardColumnsRequest = { column_ids: columnIds };
    return this.api.put<BoardColumnDto[]>(`/boards/${boardId}/columns/reorder`, body);
  }

  addCard(boardId: number, payload: AddBoardCardRequest): Observable<BoardCardPlacementDto> {
    return this.api.post<BoardCardPlacementDto>(`/boards/${boardId}/cards`, payload);
  }

  removeCard(boardId: number, workPackageId: number): Observable<void> {
    return this.api.delete<void>(`/boards/${boardId}/cards/${workPackageId}`);
  }

  moveCard(boardId: number, payload: MoveBoardCardRequest): Observable<MoveBoardCardResponse> {
    return this.api.post<MoveBoardCardResponse>(`/boards/${boardId}/cards/move`, payload);
  }
}

import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  BatchFinancialSummaryResponse,
  CreateExpenseRequest,
  CreateFinancialAccountRequest,
  CreateSaleRequest,
  ExpenseCategoryDto,
  ExpenseDto,
  ExpenseQuery,
  FinancialAccountDto,
  FinancialLedgerEntryDto,
  FinancialLedgerQuery,
  SaleDto,
  SaleQuery,
  SaleResponse,
  TransferFundsRequest,
  TransferFundsResponse,
  UpdateFinancialAccountRequest,
} from "@/types/operations";

export class FinanceService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listExpenseCategories(): Promise<ExpenseCategoryDto[]> {
    return this.getClient().listExpenseCategories();
  }

  listExpenses(query?: ExpenseQuery): Promise<ExpenseDto[]> {
    return this.getClient().listExpenses(query);
  }

  recordExpense(payload: CreateExpenseRequest): Promise<ExpenseDto> {
    return this.getClient().recordExpense(payload);
  }

  listSales(query?: SaleQuery): Promise<SaleDto[]> {
    return this.getClient().listSales(query);
  }

  recordSale(payload: CreateSaleRequest): Promise<SaleResponse> {
    return this.getClient().recordSale(payload);
  }

  getBatchFinancialSummary(
    batchId: string,
  ): Promise<BatchFinancialSummaryResponse> {
    return this.getClient().getBatchFinancialSummary(batchId);
  }

  listAccounts(): Promise<FinancialAccountDto[]> {
    return this.getClient().listFinancialAccounts();
  }

  createAccount(
    payload: CreateFinancialAccountRequest,
  ): Promise<FinancialAccountDto> {
    return this.getClient().createFinancialAccount(payload);
  }

  updateAccount(
    accountId: string,
    payload: UpdateFinancialAccountRequest,
  ): Promise<FinancialAccountDto> {
    return this.getClient().updateFinancialAccount(accountId, payload);
  }

  listAccountLedger(
    accountId: string,
    query?: FinancialLedgerQuery,
  ): Promise<FinancialLedgerEntryDto[]> {
    return this.getClient().listFinancialAccountLedger(accountId, query);
  }

  transferFunds(payload: TransferFundsRequest): Promise<TransferFundsResponse> {
    return this.getClient().transferFinancialFunds(payload);
  }
}

export const financeService = new FinanceService();

import type {
  BatchDetailDto,
  BatchFinancialSummaryResponse,
  CalculationResultFcrSummary,
  EnclosureDto,
  SpeciesCategory,
  SpeciesDto,
} from "@ternakmatric/api-contracts";

export interface DashboardBatchRow {
  batch: BatchDetailDto;
  speciesName: string;
  speciesCategory: SpeciesCategory | string;
  enclosureName: string;
  fcr: CalculationResultFcrSummary | null;
  financialSummary: BatchFinancialSummaryResponse | null;
  species?: SpeciesDto;
  enclosure?: EnclosureDto;
}

export interface MetricCardItem {
  label: string;
  value: string;
  hint: string;
}

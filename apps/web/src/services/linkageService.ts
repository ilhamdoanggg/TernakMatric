import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  BatchTraceabilityCardDto,
  BuyerDto,
  CreateBuyerRequest,
  CreateGroupBuyingPoolRequest,
  CreateHarvestListingRequest,
  CreateOfftakeOfferRequest,
  CreatePurchaseOrderRequest,
  CreateSupplierCatalogItemRequest,
  CreateSupplierRequest,
  FulfillOfftakeOfferRequest,
  FulfillOfftakeOfferResponse,
  GroupBuyingPoolDto,
  HarvestListingCreateResponse,
  HarvestListingDto,
  HarvestListingsQuery,
  OfftakeOfferDto,
  OfftakeOffersQuery,
  PurchaseOrderDto,
  PurchaseOrdersQuery,
  ReceivePurchaseOrderRequest,
  ReceivePurchaseOrderResponse,
  RespondOfftakeOfferRequest,
  SupplierCatalogItemDto,
  SupplierDto,
  SuppliersQuery,
  UpdatePurchaseOrderStatusRequest,
} from "@/types/operations";

export class LinkageService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listSuppliers(query?: SuppliersQuery): Promise<SupplierDto[]> {
    return this.getClient().listSuppliers(query);
  }

  createSupplier(payload: CreateSupplierRequest): Promise<SupplierDto> {
    return this.getClient().createSupplier(payload);
  }

  listSupplierCatalog(supplierId: string): Promise<SupplierCatalogItemDto[]> {
    return this.getClient().listSupplierCatalog(supplierId);
  }

  createSupplierCatalogItem(
    supplierId: string,
    payload: CreateSupplierCatalogItemRequest,
  ): Promise<SupplierCatalogItemDto> {
    return this.getClient().createSupplierCatalogItem(supplierId, payload);
  }

  listGroupBuyingPools(): Promise<GroupBuyingPoolDto[]> {
    return this.getClient().listGroupBuyingPools();
  }

  createGroupBuyingPool(
    payload: CreateGroupBuyingPoolRequest,
  ): Promise<GroupBuyingPoolDto> {
    return this.getClient().createGroupBuyingPool(payload);
  }

  listPurchaseOrders(
    query?: PurchaseOrdersQuery,
  ): Promise<PurchaseOrderDto[]> {
    return this.getClient().listPurchaseOrders(query);
  }

  createPurchaseOrder(
    payload: CreatePurchaseOrderRequest,
  ): Promise<PurchaseOrderDto> {
    return this.getClient().createPurchaseOrder(payload);
  }

  updatePurchaseOrderStatus(
    poId: string,
    payload: UpdatePurchaseOrderStatusRequest,
  ): Promise<PurchaseOrderDto> {
    return this.getClient().updatePurchaseOrderStatus(poId, payload);
  }

  receivePurchaseOrder(
    poId: string,
    payload: ReceivePurchaseOrderRequest,
  ): Promise<ReceivePurchaseOrderResponse> {
    return this.getClient().receivePurchaseOrder(poId, payload);
  }

  listBuyers(): Promise<BuyerDto[]> {
    return this.getClient().listBuyers();
  }

  createBuyer(payload: CreateBuyerRequest): Promise<BuyerDto> {
    return this.getClient().createBuyer(payload);
  }

  listHarvestListings(
    query?: HarvestListingsQuery,
  ): Promise<HarvestListingDto[]> {
    return this.getClient().listHarvestListings(query);
  }

  createHarvestListing(
    payload: CreateHarvestListingRequest,
  ): Promise<HarvestListingCreateResponse> {
    return this.getClient().createHarvestListing(payload);
  }

  getBatchTraceability(batchId: string): Promise<BatchTraceabilityCardDto> {
    return this.getClient().getBatchTraceability(batchId);
  }

  listOfftakeOffers(query?: OfftakeOffersQuery): Promise<OfftakeOfferDto[]> {
    return this.getClient().listOfftakeOffers(query);
  }

  createOfftakeOffer(
    payload: CreateOfftakeOfferRequest,
  ): Promise<OfftakeOfferDto> {
    return this.getClient().createOfftakeOffer(payload);
  }

  respondOfftakeOffer(
    offerId: string,
    payload: RespondOfftakeOfferRequest,
  ): Promise<OfftakeOfferDto> {
    return this.getClient().respondOfftakeOffer(offerId, payload);
  }

  fulfillOfftakeOffer(
    offerId: string,
    payload: FulfillOfftakeOfferRequest,
  ): Promise<FulfillOfftakeOfferResponse> {
    return this.getClient().fulfillOfftakeOffer(offerId, payload);
  }
}

export const linkageService = new LinkageService();

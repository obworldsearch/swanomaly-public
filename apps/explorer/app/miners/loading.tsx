import { ListSkeleton } from "@/components/Skeletons";

export default function Loading() {
  return <ListSkeleton label="Loading the miners" rows={6} cols={5} />;
}
